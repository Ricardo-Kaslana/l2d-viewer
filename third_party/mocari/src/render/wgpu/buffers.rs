use wgpu::util::DeviceExt;

use crate::moc3::{Moc3DrawableBlendMode, Moc3DrawableMesh};
use crate::render::common::{
    ClippingRect, DrawableInfo, DrawableVertex, draw_order_indices_from, encode_indices,
    encode_vertices_from_drawable,
};

pub fn drawable_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 8,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 16,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 20,
            shader_location: 3,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 32,
            shader_location: 4,
        },
    ];

    wgpu::VertexBufferLayout {
        array_stride: DrawableVertex::STRIDE as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

#[derive(Debug)]
pub struct WgpuDrawableBuffers {
    vertex_revision: usize,
    /// The model-wide vertex buffer every drawable shares.
    vertex_buffer: wgpu::Buffer,
    vertex_offset: u64,
    vertex_len: u64,
    index_buffer: wgpu::Buffer,
    vertex_count: u32,
    index_count: u32,
    indices: Vec<u16>,
    info: DrawableInfo,
}

impl WgpuDrawableBuffers {
    pub fn vertex_buffer(&self) -> &wgpu::Buffer {
        &self.vertex_buffer
    }

    /// The drawable's own bytes inside the shared vertex buffer.
    pub fn vertex_buffer_slice(&self) -> wgpu::BufferSlice<'_> {
        self.vertex_buffer
            .slice(self.vertex_offset..self.vertex_offset + self.vertex_len)
    }

    pub fn index_buffer(&self) -> &wgpu::Buffer {
        &self.index_buffer
    }

    pub fn index_count(&self) -> u32 {
        self.index_count
    }

    pub fn is_empty(&self) -> bool {
        self.vertex_count == 0 || self.index_count == 0
    }

    pub fn is_visible(&self) -> bool {
        !self.is_empty() && self.info.is_visible()
    }

    pub fn info(&self) -> &DrawableInfo {
        &self.info
    }

    pub fn texture_index(&self) -> i32 {
        self.info.texture_index()
    }

    pub fn blend_mode(&self) -> Moc3DrawableBlendMode {
        self.info.blend_mode()
    }

    pub fn opacity(&self) -> f32 {
        self.info.opacity()
    }

    pub fn draw_order(&self) -> f32 {
        self.info.draw_order()
    }

    pub fn render_order(&self) -> i32 {
        self.info.render_order()
    }

    pub fn masks(&self) -> &[i32] {
        self.info.masks()
    }

    pub fn inverted_mask(&self) -> bool {
        self.info.inverted_mask()
    }

    pub fn bounds(&self) -> Option<ClippingRect> {
        self.info.bounds()
    }
}

#[derive(Debug)]
pub struct WgpuMeshBuffers {
    drawables: Vec<WgpuDrawableBuffers>,
    draw_order_indices: Vec<usize>,
    /// Shadow copy of the shared vertex buffer, used to detect changed bytes
    /// and as the staging source for the single upload per frame.
    vertex_shadow: Vec<u8>,
    /// Reused encode target for one drawable's vertices.
    vertex_scratch: Vec<u8>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct WgpuMeshUpdate {
    uploaded_drawables: usize,
    bounds_changed: bool,
    visibility_changed: bool,
}

impl WgpuMeshUpdate {
    pub fn uploaded_drawables(&self) -> usize {
        self.uploaded_drawables
    }

    pub fn bounds_changed(&self) -> bool {
        self.bounds_changed
    }

    pub fn visibility_changed(&self) -> bool {
        self.visibility_changed
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WgpuMeshUpdateError {
    #[error("drawable count changed from {expected} to {actual}")]
    DrawableCount { expected: usize, actual: usize },
    #[error("drawable {drawable_index} vertex count changed from {expected} to {actual}")]
    VertexCount {
        drawable_index: usize,
        expected: usize,
        actual: usize,
    },
    #[error("drawable {drawable_index} index count changed from {expected} to {actual}")]
    IndexCount {
        drawable_index: usize,
        expected: usize,
        actual: usize,
    },
    #[error("drawable {drawable_index} indices changed")]
    Indices { drawable_index: usize },
    #[error("drawable {drawable_index} texture index changed from {expected} to {actual}")]
    TextureIndex {
        drawable_index: usize,
        expected: i32,
        actual: i32,
    },
    #[error("drawable {drawable_index} blend mode changed from {expected:?} to {actual:?}")]
    BlendMode {
        drawable_index: usize,
        expected: Moc3DrawableBlendMode,
        actual: Moc3DrawableBlendMode,
    },
    #[error("drawable {drawable_index} masks changed")]
    Masks { drawable_index: usize },
    #[error("drawable {drawable_index} inverted mask changed from {expected} to {actual}")]
    InvertedMask {
        drawable_index: usize,
        expected: bool,
        actual: bool,
    },
}

impl WgpuMeshBuffers {
    pub fn from_drawables(device: &wgpu::Device, meshes: &[Moc3DrawableMesh]) -> Option<Self> {
        // One vertex buffer for the whole model: several hundred per-drawable
        // buffers turn the per-frame upload into one write per drawable, which
        // costs more CPU than the bytes themselves (measured at ~3 ms/frame for
        // an 878-drawable model).
        let mut vertex_shadow = Vec::new();
        let mut scratch = Vec::new();
        for mesh in meshes {
            encode_vertices_from_drawable(mesh, &mut scratch);
            vertex_shadow.extend_from_slice(&scratch);
        }
        let spans = vertex_spans(meshes.iter().map(|mesh| mesh.vertices().len()));
        if u64::try_from(vertex_shadow.len()).ok()?
            != spans.last().map_or(0, |&(offset, len)| offset + len)
        {
            return None;
        }
        let vertex_buffer = create_shared_vertex_buffer(device, &vertex_shadow);
        let mut drawables = Vec::with_capacity(meshes.len());
        for (mesh, (vertex_offset, vertex_len)) in meshes.iter().zip(spans) {
            drawables.push(create_wgpu_drawable_buffers(
                device,
                mesh,
                &vertex_buffer,
                vertex_offset,
                vertex_len,
            )?);
        }
        let draw_order_indices = draw_order_indices_from(
            drawables.len(),
            |index| drawables[index].draw_order(),
            |index| drawables[index].render_order(),
        );

        Some(Self {
            drawables,
            draw_order_indices,
            vertex_shadow,
            vertex_scratch: Vec::new(),
        })
    }

    pub fn drawables(&self) -> &[WgpuDrawableBuffers] {
        &self.drawables
    }

    pub fn drawable_infos(&self) -> Vec<DrawableInfo> {
        self.drawables.iter().map(|d| d.info.clone()).collect()
    }

    pub(crate) fn iter_drawable_infos(&self) -> impl Iterator<Item = &DrawableInfo> {
        self.drawables.iter().map(WgpuDrawableBuffers::info)
    }

    pub(crate) fn drawable_bounds(&self, drawable_index: usize) -> Option<ClippingRect> {
        self.drawables
            .get(drawable_index)
            .and_then(WgpuDrawableBuffers::bounds)
    }

    pub fn draw_order_indices(&self) -> &[usize] {
        &self.draw_order_indices
    }

    pub fn update_drawables(
        &mut self,
        queue: &wgpu::Queue,
        meshes: &[Moc3DrawableMesh],
    ) -> Result<WgpuMeshUpdate, WgpuMeshUpdateError> {
        if self.drawables.len() != meshes.len() {
            return Err(WgpuMeshUpdateError::DrawableCount {
                expected: self.drawables.len(),
                actual: meshes.len(),
            });
        }

        for (drawable_index, (drawable, mesh)) in self.drawables.iter().zip(meshes).enumerate() {
            if drawable.vertex_revision != mesh.vertex_revision() {
                validate_drawable_update(drawable_index, drawable, mesh)?;
            }
        }

        let mut scratch = std::mem::take(&mut self.vertex_scratch);
        let mut dirty_start: Option<u64> = None;
        let mut dirty_end = 0u64;
        let mut uploads = 0;
        let mut bounds_changed = false;
        let mut visibility_changed = false;
        let mut order_changed = false;
        for (drawable, mesh) in self.drawables.iter_mut().zip(meshes) {
            let vertices_changed = drawable.vertex_revision != mesh.vertex_revision();
            if vertices_changed {
                encode_vertices_from_drawable(mesh, &mut scratch);
                let encoded_fits = u64::try_from(scratch.len()) == Ok(drawable.vertex_len);
                if encoded_fits
                    && stage_vertex_update(
                        &mut self.vertex_shadow,
                        drawable.vertex_offset,
                        &scratch,
                    )
                {
                    dirty_start = Some(
                        dirty_start.map_or(drawable.vertex_offset, |low| low.min(drawable.vertex_offset)),
                    );
                    dirty_end = dirty_end.max(drawable.vertex_offset + drawable.vertex_len);
                    uploads += 1;
                }
            }
            let was_visible = drawable.is_visible();
            let old_bounds = drawable.info.bounds();
            order_changed |= crate::core::draw_order_from_raw(drawable.draw_order())
                != crate::core::draw_order_from_raw(mesh.draw_order())
                || drawable.render_order() != mesh.render_order();
            drawable.info.update(mesh, vertices_changed);
            bounds_changed |= old_bounds != drawable.info.bounds();
            visibility_changed |= was_visible != drawable.is_visible();
            drawable.vertex_revision = mesh.vertex_revision();
        }
        self.vertex_scratch = scratch;
        // One upload per frame covers every changed drawable. Drawables are
        // packed in model order, so an animated model's changed span is
        // contiguous enough that the copy stays negligible next to the
        // per-drawable submit cost it replaces.
        if let Some(start) = dirty_start
            && let Some(buffer) = self.drawables.first().map(WgpuDrawableBuffers::vertex_buffer)
        {
            queue.write_buffer(
                buffer,
                start,
                &self.vertex_shadow[start as usize..dirty_end as usize],
            );
        }
        if order_changed {
            self.draw_order_indices = draw_order_indices_from(
                self.drawables.len(),
                |index| self.drawables[index].draw_order(),
                |index| self.drawables[index].render_order(),
            );
        }

        Ok(WgpuMeshUpdate {
            uploaded_drawables: uploads,
            bounds_changed,
            visibility_changed,
        })
    }
}

fn validate_drawable_update(
    drawable_index: usize,
    drawable: &WgpuDrawableBuffers,
    mesh: &Moc3DrawableMesh,
) -> Result<(), WgpuMeshUpdateError> {
    validate_count(
        drawable.vertex_count as usize,
        mesh.vertices().len(),
        WgpuMeshUpdateError::VertexCount {
            drawable_index,
            expected: drawable.vertex_count as usize,
            actual: mesh.vertices().len(),
        },
    )?;
    validate_count(
        drawable.index_count as usize,
        mesh.indices().len(),
        WgpuMeshUpdateError::IndexCount {
            drawable_index,
            expected: drawable.index_count as usize,
            actual: mesh.indices().len(),
        },
    )?;
    validate_unchanged(
        drawable.indices.as_slice(),
        mesh.indices(),
        WgpuMeshUpdateError::Indices { drawable_index },
    )?;
    validate_unchanged(
        &drawable.texture_index(),
        &mesh.texture_index(),
        WgpuMeshUpdateError::TextureIndex {
            drawable_index,
            expected: drawable.texture_index(),
            actual: mesh.texture_index(),
        },
    )?;
    validate_unchanged(
        &drawable.blend_mode(),
        &mesh.blend_mode(),
        WgpuMeshUpdateError::BlendMode {
            drawable_index,
            expected: drawable.blend_mode(),
            actual: mesh.blend_mode(),
        },
    )?;
    validate_unchanged(
        drawable.masks(),
        mesh.masks(),
        WgpuMeshUpdateError::Masks { drawable_index },
    )?;
    validate_unchanged(
        &drawable.inverted_mask(),
        &mesh.is_inverted_mask(),
        WgpuMeshUpdateError::InvertedMask {
            drawable_index,
            expected: drawable.inverted_mask(),
            actual: mesh.is_inverted_mask(),
        },
    )?;

    Ok(())
}

fn validate_count(
    expected: usize,
    actual: usize,
    error: WgpuMeshUpdateError,
) -> Result<(), WgpuMeshUpdateError> {
    if expected == actual {
        Ok(())
    } else {
        Err(error)
    }
}

fn validate_unchanged<T: PartialEq + ?Sized>(
    expected: &T,
    actual: &T,
    error: WgpuMeshUpdateError,
) -> Result<(), WgpuMeshUpdateError> {
    if expected == actual {
        Ok(())
    } else {
        Err(error)
    }
}

pub fn create_wgpu_drawable_buffers(
    device: &wgpu::Device,
    mesh: &Moc3DrawableMesh,
    vertex_buffer: &wgpu::Buffer,
    vertex_offset: u64,
    vertex_len: u64,
) -> Option<WgpuDrawableBuffers> {
    let index_bytes = encode_indices(mesh.indices());
    let vertex_count = u32::try_from(mesh.vertices().len()).ok()?;
    let index_count = u32::try_from(mesh.indices().len()).ok()?;
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("live2d.drawable.indices"),
        contents: &index_bytes,
        usage: wgpu::BufferUsages::INDEX,
    });

    Some(WgpuDrawableBuffers {
        vertex_revision: mesh.vertex_revision(),
        vertex_buffer: vertex_buffer.clone(),
        vertex_offset,
        vertex_len,
        index_buffer,
        vertex_count,
        index_count,
        indices: mesh.indices().to_vec(),
        info: DrawableInfo::from_mesh(mesh),
    })
}

/// Creates the model-wide vertex buffer.
///
/// wgpu rejects zero-sized buffers; a degenerate model gets a minimal one and
/// never draws from it because every drawable reports `is_empty()`.
fn create_shared_vertex_buffer(device: &wgpu::Device, contents: &[u8]) -> wgpu::Buffer {
    let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
    if contents.is_empty() {
        return device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("live2d.drawable.vertices"),
            size: 4,
            usage,
            mapped_at_creation: false,
        });
    }
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("live2d.drawable.vertices"),
        contents,
        usage,
    })
}

/// Byte offset and length of every drawable inside the shared vertex buffer.
///
/// The offsets stay `COPY_BUFFER_ALIGNMENT`-aligned because
/// [`DrawableVertex::STRIDE`] is a multiple of four, which is what
/// `Queue::write_buffer` requires.
fn vertex_spans(vertex_counts: impl IntoIterator<Item = usize>) -> Vec<(u64, u64)> {
    let stride = DrawableVertex::STRIDE as u64;
    let mut offset = 0u64;
    vertex_counts
        .into_iter()
        .map(|count| {
            let len = u64::try_from(count).unwrap_or(0) * stride;
            let span = (offset, len);
            offset += len;
            span
        })
        .collect()
}

/// Copies a drawable's encoded vertices into the shadow buffer.
///
/// Returns `false` when the shadow already holds those bytes, which is common
/// for drawables whose vertex revision changed without a visible difference;
/// re-uploading them would cost a staging copy for every drawable in the model.
fn stage_vertex_update(shadow: &mut [u8], offset: u64, bytes: &[u8]) -> bool {
    let Ok(start) = usize::try_from(offset) else {
        return false;
    };
    let Some(end) = start.checked_add(bytes.len()) else {
        return false;
    };
    let Some(slot) = shadow.get_mut(start..end) else {
        return false;
    };
    if slot == bytes {
        return false;
    }
    slot.copy_from_slice(bytes);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_spans_are_contiguous_and_upload_aligned() {
        let spans = vertex_spans([3usize, 0, 5]);
        assert_eq!(spans, [(0, 132), (132, 0), (132, 220)]);
        for &(offset, _) in &spans {
            assert_eq!(offset % 4, 0, "write_buffer needs a four-byte alignment");
        }
        assert_eq!(spans.last().unwrap().0 + spans.last().unwrap().1, 352);
    }

    #[test]
    fn stage_vertex_update_reports_only_changed_bytes() {
        let mut shadow = vec![0u8; 8];
        assert!(stage_vertex_update(&mut shadow, 0, &[1, 2, 3, 4]));
        assert_eq!(shadow, [1, 2, 3, 4, 0, 0, 0, 0]);

        // Identical bytes do not count as an upload.
        assert!(!stage_vertex_update(&mut shadow, 0, &[1, 2, 3, 4]));

        // A later drawable reuses its own span.
        assert!(stage_vertex_update(&mut shadow, 4, &[5, 6, 7, 8]));
        assert_eq!(shadow, [1, 2, 3, 4, 5, 6, 7, 8]);

        // Out-of-range writes are ignored instead of panicking.
        assert!(!stage_vertex_update(&mut shadow, 6, &[9, 9, 9, 9]));
        assert_eq!(shadow, [1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
