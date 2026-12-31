//! glTF: a scene as JSON, with its numbers in files beside it, in itself, or both packed in one (GLB).

use crate::obj::part;
use crate::soup::{Color, Soup, stood_up};
use crate::trouble::Trouble;
use crate::worker::beside;
use serde::Deserialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The most bytes of all its files together.
const MOST_BYTES: u64 = 2 << 30;
/// How deep a thing can be in others.
const DEEPEST: usize = 256;
/// How many things a scene shows at most, those in others counted each time.
const MOST_NODES: usize = 200_000;

const TRIANGLES: u32 = 4;
const STRIP: u32 = 5;
const FAN: u32 = 6;

/// What a place becomes, a column for each of the four numbers.
type Matrix = [[f64; 4]; 4];
const SAME: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Document {
    scene: Option<usize>,
    scenes: Vec<Scene>,
    nodes: Vec<Node>,
    meshes: Vec<Mesh>,
    accessors: Vec<Accessor>,
    buffer_views: Vec<BufferView>,
    buffers: Vec<Buffer>,
    materials: Vec<Material>,
    extensions_required: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Scene {
    nodes: Vec<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Node {
    children: Vec<usize>,
    mesh: Option<usize>,
    matrix: Option<[f64; 16]>,
    translation: Option<[f64; 3]>,
    rotation: Option<[f64; 4]>,
    scale: Option<[f64; 3]>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Mesh {
    primitives: Vec<Primitive>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Primitive {
    attributes: Attributes,
    indices: Option<usize>,
    material: Option<usize>,
    mode: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "UPPERCASE", default)]
struct Attributes {
    position: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Accessor {
    buffer_view: Option<usize>,
    byte_offset: usize,
    component_type: u32,
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    sparse: Option<Sparse>,
}

/// Values that take the place of some of the others.
#[derive(Debug, Deserialize)]
struct Sparse {
    count: usize,
    indices: SparsePart,
    values: SparsePart,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparsePart {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    #[serde(default)]
    component_type: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct BufferView {
    buffer: usize,
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Buffer {
    uri: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Material {
    pbr_metallic_roughness: Pbr,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Pbr {
    base_color_factor: Option<[f64; 4]>,
}

/// Reads the `file` that is at `path`.
///
/// # Errors
///
/// When it isn't one, is damaged, or needs what isn't there.
pub(crate) fn read(path: &Path, mut file: File, soup: &mut Soup) -> Result<(), Trouble> {
    let mut bytes = Vec::new();
    (&mut file).take(MOST_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err(Trouble::TooBig);
    }
    let (json, packed) = if bytes.starts_with(b"glTF") {
        chunks(&bytes).ok_or(Trouble::Damaged)?
    } else {
        (bytes.as_slice(), None)
    };
    let document: Document = serde_json::from_slice(json).map_err(|_| Trouble::Damaged)?;
    // Without these, there is nothing where the triangles should be.
    let way = [
        "KHR_draco_mesh_compression",
        "EXT_meshopt_compression",
        "KHR_meshopt_compression",
    ];
    if let Some(way) = way
        .iter()
        .find(|way| document.extensions_required.iter().any(|need| need == *way))
    {
        return Err(Trouble::Packed((*way).to_owned()));
    }
    let mut left = MOST_BYTES;
    let mut buffers = Vec::with_capacity(document.buffers.len().min(1024));
    for buffer in &document.buffers {
        let data = buffer_of(buffer, path, packed, left)?;
        left = left.saturating_sub(data.len() as u64);
        buffers.push(data);
    }
    let mut show = Show {
        document: &document,
        buffers,
        shown: 0,
        soup,
    };
    let scene = document.scenes.get(document.scene.unwrap_or(0));
    match scene {
        Some(scene) => {
            for &node in &scene.nodes {
                show.node(node, SAME, 0)?;
            }
        }
        // A library of things without a scene.
        None => {
            for mesh in 0..document.meshes.len() {
                show.mesh(mesh, &SAME)?;
            }
        }
    }
    Ok(())
}

/// The JSON and the numbers in a packed one.
fn chunks(bytes: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let chunk = |at: usize| {
        let length = usize::try_from(number(at)?).ok()?;
        let from = at + 8;
        Some((number(at + 4)?, bytes.get(from..from.checked_add(length)?)?))
    };
    let (kind, json) = chunk(12)?;
    (kind == u32::from_le_bytes(*b"JSON")).then_some(())?;
    let packed = chunk(20 + json.len()).filter(|(kind, _)| *kind == u32::from_le_bytes(*b"BIN\0"));
    Some((json, packed.map(|(_, bytes)| bytes)))
}

/// The numbers of `buffer`, at most `most` bytes of them.
///
/// # Errors
///
/// When its file isn't beside the one at `path`, or it is too big.
fn buffer_of<'a>(
    buffer: &Buffer,
    path: &Path,
    packed: Option<&'a [u8]>,
    most: u64,
) -> Result<std::borrow::Cow<'a, [u8]>, Trouble> {
    let Some(uri) = &buffer.uri else {
        return Ok(packed.unwrap_or_default().into());
    };
    if let Some(data) = uri.strip_prefix("data:") {
        let (_, data) = data.split_once(";base64,").ok_or(Trouble::Damaged)?;
        return Ok(base64(data).ok_or(Trouble::Damaged)?.into());
    }
    let name = unescaped(uri);
    // What leads out of the folder or into the net isn't followed.
    let file = beside(path, &name).and_then(|at| File::open(at).ok());
    let mut bytes = Vec::new();
    file.ok_or(Trouble::Missing(name))?
        .take(most + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(Trouble::TooBig);
    }
    Ok(bytes.into())
}

/// `uri` with the letters that `%20` and the like stand for.
fn unescaped(uri: &str) -> String {
    let mut bytes = Vec::with_capacity(uri.len());
    let mut rest = uri.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let code = after
            .get(..2)
            .filter(|_| byte == b'%')
            .and_then(|code| std::str::from_utf8(code).ok());
        if let Some(byte) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            bytes.push(byte);
            rest = after.get(2..).unwrap_or_default();
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// What `text` stands for.
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0_u32, 0);
    for letter in text
        .bytes()
        .filter(|letter| *letter != b'=' && !letter.is_ascii_whitespace())
    {
        let six = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        held = (held << 6) | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits).to_le_bytes()[0]);
        }
    }
    Some(bytes)
}

/// The scene as it is gone through.
struct Show<'a> {
    document: &'a Document,
    buffers: Vec<std::borrow::Cow<'a, [u8]>>,
    shown: usize,
    soup: &'a mut Soup,
}

impl Show<'_> {
    /// Shows the thing number `node` with all in it, which stands at `outer`.
    ///
    /// # Errors
    ///
    /// When it isn't there, or there are too many.
    fn node(&mut self, node: usize, outer: Matrix, deep: usize) -> Result<(), Trouble> {
        self.shown += 1;
        if self.shown > MOST_NODES || deep > DEEPEST {
            return Err(Trouble::TooBig);
        }
        let node = self.document.nodes.get(node).ok_or(Trouble::Damaged)?;
        let place = times(&outer, &node.place());
        if let Some(mesh) = node.mesh {
            self.mesh(mesh, &place)?;
        }
        for &child in &node.children {
            self.node(child, place, deep + 1)?;
        }
        Ok(())
    }

    /// Shows the shape number `mesh` at `place`.
    ///
    /// # Errors
    ///
    /// When it isn't there.
    fn mesh(&mut self, mesh: usize, place: &Matrix) -> Result<(), Trouble> {
        for primitive in &self.document.meshes.get(mesh).ok_or(Trouble::Damaged)?.primitives {
            let mode = primitive.mode.unwrap_or(TRIANGLES);
            // Points and lines are left out.
            let (Some(corners), TRIANGLES | STRIP | FAN) = (primitive.attributes.position, mode) else {
                continue;
            };
            let corners: Vec<[f64; 3]> = self
                .corners(corners)
                .ok_or(Trouble::Damaged)?
                .into_iter()
                .map(|at| stood_up(moved(at, place)))
                .collect();
            let order = match primitive.indices {
                Some(indices) => self.order(indices).ok_or(Trouble::Damaged)?,
                None => (0..corners.len()).collect(),
            };
            let color = primitive
                .material
                .and_then(|at| self.document.materials.get(at))
                .and_then(Material::color);
            let mut add = |three: [usize; 3]| {
                let [a, b, c] = three.map(|at| corners.get(at).copied());
                let (Some(a), Some(b), Some(c)) = (a, b, c) else {
                    return Err(Trouble::Damaged);
                };
                self.soup.add([a, b, c], color);
                Ok(())
            };
            match mode {
                STRIP => order.array_windows().try_for_each(|three| add(*three))?,
                FAN => order
                    .windows(2)
                    .skip(1)
                    .try_for_each(|two| add([order[0], two[0], two[1]]))?,
                _ => order.as_chunks().0.iter().try_for_each(|three| add(*three))?,
            }
        }
        Ok(())
    }

    /// The bytes of the view number `view` from `offset` on, and how far one value is from the next, if it says so.
    fn view(&self, view: usize, offset: usize) -> Option<(&[u8], Option<usize>)> {
        let view = self.document.buffer_views.get(view)?;
        let end = view.byte_offset.checked_add(view.byte_length)?;
        let bytes = self.buffers.get(view.buffer)?.get(view.byte_offset..end)?;
        Some((bytes.get(offset..)?, view.byte_stride))
    }

    /// The places that the values number `at` are.
    fn corners(&self, at: usize) -> Option<Vec<[f64; 3]>> {
        let values = self.document.accessors.get(at)?;
        if values.kind != "VEC3" {
            return None;
        }
        let size = size_of(values.component_type)?;
        let three = |bytes: &[u8]| {
            let mut each = bytes
                .chunks_exact(size)
                .map(|bytes| value(bytes, values.component_type, values.normalized));
            Some([each.next()??, each.next()??, each.next()??])
        };
        let mut corners = match values.buffer_view {
            Some(view) => {
                let (bytes, stride) = self.view(view, values.byte_offset)?;
                let stride = stride.filter(|stride| *stride > 0).unwrap_or(size * 3);
                let corners: Option<Vec<_>> = (0..values.count)
                    .map(|at| three(bytes.get(at.checked_mul(stride)?..)?))
                    .collect();
                corners?
            }
            // All zero, but for those that take their place.
            None if values.sparse.is_some() && values.count <= 1 << 26 => vec![[0.; 3]; values.count],
            None => return None,
        };
        if let Some(sparse) = &values.sparse {
            let (indices, _) = self.view(sparse.indices.buffer_view, sparse.indices.byte_offset)?;
            let (others, _) = self.view(sparse.values.buffer_view, sparse.values.byte_offset)?;
            let of_index = size_of(sparse.indices.component_type)?;
            let pairs = indices.chunks_exact(of_index).zip(others.chunks_exact(size * 3));
            for (index, other) in pairs.take(sparse.count) {
                let index = usize::try_from(whole(index)?).ok()?;
                *corners.get_mut(index)? = three(other)?;
            }
        }
        Some(corners)
    }

    /// In which order the corners make triangles, as the values number `at` say.
    fn order(&self, at: usize) -> Option<Vec<usize>> {
        let values = self.document.accessors.get(at)?;
        let size = size_of(values.component_type)?;
        let (bytes, _) = self.view(values.buffer_view?, values.byte_offset)?;
        let bytes = bytes.get(..values.count.checked_mul(size)?)?;
        bytes
            .chunks_exact(size)
            .map(|bytes| usize::try_from(whole(bytes)?).ok())
            .collect()
    }
}

impl Node {
    /// Where it stands in what it is in.
    fn place(&self) -> Matrix {
        if let Some(matrix) = self.matrix {
            let (columns, _) = matrix.as_chunks::<4>();
            return [0, 1, 2, 3].map(|at| columns[at]);
        }
        let [x, y, z, w] = self.rotation.unwrap_or([0., 0., 0., 1.]);
        let scale = self.scale.unwrap_or([1.; 3]);
        let [right, up, back] = self.translation.unwrap_or_default();
        let turned = [
            [1. - 2. * (y * y + z * z), 2. * (x * y + z * w), 2. * (x * z - y * w)],
            [2. * (x * y - z * w), 1. - 2. * (x * x + z * z), 2. * (y * z + x * w)],
            [2. * (x * z + y * w), 2. * (y * z - x * w), 1. - 2. * (x * x + y * y)],
        ];
        let column = |at: usize| {
            let [a, b, c] = turned[at].map(|value| value * scale[at]);
            [a, b, c, 0.]
        };
        [column(0), column(1), column(2), [right, up, back, 1.]]
    }
}

impl Material {
    /// Its color, which is kept by how much light it is and shown by how bright it looks.
    fn color(&self) -> Option<Color> {
        let [red, green, blue, _] = self.pbr_metallic_roughness.base_color_factor?;
        Some([red, green, blue].map(|light| {
            part(if light <= 0.003_130_8 {
                light * 12.92
            } else {
                1.055 * light.powf(1. / 2.4) - 0.055
            })
        }))
    }
}

fn times(outer: &Matrix, inner: &Matrix) -> Matrix {
    inner.map(|column| {
        [0, 1, 2, 3].map(|row| {
            column[0] * outer[0][row]
                + column[1] * outer[1][row]
                + column[2] * outer[2][row]
                + column[3] * outer[3][row]
        })
    })
}

fn moved(at: [f64; 3], place: &Matrix) -> [f64; 3] {
    [0, 1, 2].map(|row| at[0] * place[0][row] + at[1] * place[1][row] + at[2] * place[2][row] + place[3][row])
}

/// How many bytes a number of this kind has.
fn size_of(kind: u32) -> Option<usize> {
    Some(match kind {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        _ => return None,
    })
}

/// A whole number that isn't below zero.
fn whole(bytes: &[u8]) -> Option<u32> {
    Some(match *bytes {
        [one] => one.into(),
        [low, high] => u16::from_le_bytes([low, high]).into(),
        [a, b, c, d] => u32::from_le_bytes([a, b, c, d]),
        _ => return None,
    })
}

/// A number of this `kind`. One that is `normalized` is a part of the greatest it can be.
fn value(bytes: &[u8], kind: u32, normalized: bool) -> Option<f64> {
    let (value, most) = match (kind, bytes) {
        (5120, &[one]) => (f64::from(one.cast_signed()), 127.),
        (5121, &[one]) => (f64::from(one), 255.),
        (5122, &[low, high]) => (f64::from(i16::from_le_bytes([low, high])), 32_767.),
        (5123, &[low, high]) => (f64::from(u16::from_le_bytes([low, high])), 65_535.),
        (5126, &[a, b, c, d]) => return Some(f64::from(f32::from_le_bytes([a, b, c, d]))),
        _ => return None,
    };
    Some(if normalized { (value / most).max(-1.) } else { value })
}
