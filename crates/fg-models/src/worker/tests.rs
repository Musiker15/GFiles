//! Models made here, read as those of others are.

use super::*;
use std::fmt::Write as _;

/// A folder for the models of a test, which goes with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("fg-models-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn read(&self, name: &str, bytes: impl AsRef<[u8]>) -> Result<Model, Trouble> {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        model(&path)
    }

    /// A 3MF of these parts.
    fn threemf(&self, parts: &[(&str, &str)]) -> Result<Model, Trouble> {
        let path = self.0.join("a.3mf");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        model(&path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How many triangles it has, and how wide, deep and high it is.
fn facts(model: &Model) -> (u64, [f64; 3]) {
    (model.facts.triangles, model.facts.size)
}

fn stl(triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut bytes = b"solid as some programs begin".to_vec();
    bytes.resize(80, 0);
    bytes.extend(u32::try_from(triangles.len()).unwrap().to_le_bytes());
    for triangle in triangles {
        bytes.extend([0; 12]);
        bytes.extend(triangle.iter().flatten().flat_map(|at| at.to_le_bytes()));
        bytes.extend([0; 2]);
    }
    bytes
}

const TWO: [[[f32; 3]; 3]; 2] = [
    [[0., 0., 0.], [2., 0., 0.], [0., 3., 0.]],
    [[0., 0., 0.], [2., 0., 0.], [0., 0., 4.]],
];

#[test]
fn stl_is_read_packed_and_as_text() {
    let scratch = Scratch::new("stl");
    let packed = stl(&TWO);
    let model = scratch.read("a.stl", &packed).unwrap();
    assert_eq!(facts(&model), (2, [2., 3., 4.]));
    assert_eq!(model.facts.unit, None);
    let text = "solid a\r\n facet normal 0 0 1\r\n  outer loop\r\n   VERTEX 0 0 0\r\n   vertex 2.0e0 0 0\r\n   vertex 0 3 0\r\n  \
        endloop\r\n endfacet\r\nendsolid a\r\n";
    assert_eq!(facts(&scratch.read("b.STL", text).unwrap()), (1, [2., 3., 0.]));
    // Cut off, a subtitle, and nothing.
    for (bytes, trouble) in [
        (&packed[..packed.len() - 10], Trouble::Damaged),
        (&text.as_bytes()[..text.len() - 10], Trouble::Damaged),
        (
            &b"850STL25.011003900393700000000000000000000000000000000000000000000000000000000000000000000"[..],
            Trouble::NotOne,
        ),
        (b"no model at all", Trouble::Damaged),
        (b"", Trouble::Empty),
        (b"solid a\nendsolid a\n", Trouble::Empty),
    ] {
        assert_eq!(scratch.read("c.stl", bytes), Err(trouble), "{:?}", bytes.get(..10));
    }
}

#[test]
fn obj_has_faces_of_any_number_of_corners_and_the_colors_beside_it() {
    let scratch = Scratch::new("obj");
    std::fs::write(
        scratch.0.join("my colors.mtl"),
        "newmtl red one\nKa 0 0 0\nKd 1 0.5 0\n# more\nnewmtl none\nKd spectral a.rfl\n",
    )
    .unwrap();
    let text = "# up is the second number\nmtllib my colors.mtl\nv 0 0 0\nv 2 0 0\nv 2 5 0 0.1 0.2 0.3\nv 0 5 0\nusemtl red one\n\
        f 1/1/1 2//3 \\\n 3 4\nusemtl none\nv 0 0 -3\nf -5 -4 -1\nl 1 2\n";
    let model = scratch.read("a.obj", text).unwrap();
    // As wide as it is, three to the back, and five high.
    assert_eq!(facts(&model), (3, [2., 3., 5.]));
    let color = Some([255, 128, 0]);
    assert_eq!(model.colors, [color, color, None]);
    let compiled = [&b"\x64\x86\x02\0"[..], &[0; 60]].concat();
    for (bytes, trouble) in [
        (compiled.as_slice(), Trouble::NotOne),
        (b"some other text", Trouble::NotOne),
        (b"v 0 0 0\nv 1 0 0\nf 1 2 3\n", Trouble::Damaged),
        (b"v 0 0 0\nv 1 0 0\nv 1 1 0\nf 0 1 2\n", Trouble::Damaged),
        (b"v 0 0 0\nv 1 0 0\n", Trouble::Empty),
    ] {
        assert_eq!(scratch.read("b.obj", bytes), Err(trouble));
    }
}

const RELATIONS: (&str, &str) = (
    "_rels/.rels",
    r#"<Relationships><Relationship Target="/3D/main.model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#,
);
const MESH: &str = r#"<mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="2" z="0"/>
    <vertex x="0" y="0" z="3"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/>
    <triangle v1="0" v2="1" v3="3" pid="5" p1="1"/></triangles></mesh>"#;

#[test]
fn a_3mf_puts_its_objects_where_they_stand() {
    let scratch = Scratch::new("3mf");
    // As programs for printing save it: the shape in a part of its own, put into another object that is on the plate.
    let shape = format!(
        r##"<model><resources><basematerials id="5"><base name="a" displaycolor="#FF0000"/><base displaycolor="#00FF0080"/>
        </basematerials><object id="1" pid="5" pindex="0">{MESH}</object></resources><build/></model>"##
    );
    let main = r#"<?xml version="1.0"?><model unit="inch" xmlns:p="x"><resources><object id="2"><components>
        <component p:path="/3D/Objects/shape.model" objectid="1" transform="0 1 0 -1 0 0 0 0 1 0 0 0"/>
        <component p:path="/3D/Objects/shape.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 10 0 0"/>
        </components></object></resources><build><item objectid="2" transform="2 0 0 0 2 0 0 0 2 0 0 0"/></build></model>"#;
    let parts = [RELATIONS, ("3D/main.model", main), ("3D/Objects/shape.model", &shape)];
    let model = scratch.threemf(&parts).unwrap();
    // The first is turned, so that it goes from -2 to 0 across and to 1 to the back. The second goes from 10 to 11.
    assert_eq!(facts(&model), (4, [26., 4., 6.]));
    assert_eq!(model.facts.unit, Some(Unit::Inch));
    let (red, green) = (Some([255, 0, 0]), Some([0, 255, 0]));
    assert_eq!(model.colors, [red, green, red, green]);
}

#[test]
fn a_3mf_made_to_do_harm_ends() {
    let scratch = Scratch::new("3mf-harm");
    // Each object has ten of the one before: a million of the last.
    let mut objects = format!(r#"<object id="1">{MESH}</object>"#);
    for id in 2..9 {
        let inner = format!(r#"<component objectid="{}"/>"#, id - 1).repeat(10);
        let _ = write!(
            objects,
            r#"<object id="{id}"><components>{inner}</components></object>"#
        );
    }
    let main = |build: &str| format!("<model><resources>{objects}</resources><build>{build}</build></model>");
    let read = |build: &str| scratch.threemf(&[RELATIONS, ("3D/main.model", &main(build))]);
    assert_eq!(read(r#"<item objectid="8"/>"#), Err(Trouble::TooBig));
    assert_eq!(facts(&read(r#"<item objectid="3"/>"#).unwrap()).0, 200);
    assert_eq!(read(r#"<item objectid="77"/>"#), Err(Trouble::Damaged));
    assert_eq!(read(""), Err(Trouble::Empty));
    // One that is in itself.
    let main = r#"<model><resources><object id="1"><components><component objectid="1"/></components></object></resources>
        <build><item objectid="1"/></build></model>"#;
    assert_eq!(
        scratch.threemf(&[RELATIONS, ("3D/main.model", main)]),
        Err(Trouble::Empty)
    );
    assert_eq!(scratch.threemf(&[RELATIONS]), Err(Trouble::Damaged));
    assert_eq!(scratch.read("b.3mf", b"no ZIP"), Err(Trouble::Damaged));
}

/// Four corners of three numbers each, and two triangles of them: 48 and 6 bytes.
fn numbers() -> Vec<u8> {
    let corners: [[f32; 3]; 4] = [[0., 0., 0.], [1., 0., 0.], [0., 2., 0.], [0., 0., 3.]];
    let mut bytes: Vec<u8> = corners.iter().flatten().flat_map(|at| at.to_le_bytes()).collect();
    bytes.extend([0_u16, 1, 2, 0, 1, 3].iter().flat_map(|at| at.to_le_bytes()));
    bytes
}

fn scene(buffer: &str, mode: &str) -> String {
    format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
        "nodes":[{{"children":[1],"scale":[2,2,2]}},
            {{"mesh":0,"rotation":[0.7071067811865476,0,0,0.7071067811865476],"translation":[5,5,5]}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":9}},"indices":1,"material":0{mode}}}]}}],
        "materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[1,0.21404,0,1]}}}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3"}},
            {{"bufferView":1,"componentType":5123,"count":6,"type":"SCALAR"}}],
        "bufferViews":[{{"buffer":0,"byteLength":48}},{{"buffer":0,"byteOffset":48,"byteLength":12}}],
        "buffers":[{{{buffer}"byteLength":60}}]}}"#
    )
}

#[test]
fn gltf_is_read_with_its_numbers_beside_it_in_it_and_packed() {
    let scratch = Scratch::new("gltf");
    std::fs::write(scratch.0.join("my numbers.bin"), numbers()).unwrap();
    let beside = scene(r#""uri":"my%20numbers.bin","#, "");
    let model = scratch.read("a.gltf", &beside).unwrap();
    // Turned by a quarter, up goes to who looks, and the length of three to the back goes up. Twice as large, all of it.
    let (count, size) = facts(&model);
    assert_eq!(count, 2);
    for (size, wanted) in size.iter().zip([2., 4., 6.]) {
        assert!((size - wanted).abs() < 1e-6, "{size} isn't {wanted}");
    }
    assert_eq!(model.colors, [Some([255, 127, 0]); 2]);
    assert_eq!(model.facts.unit, Some(Unit::Meter));

    let text = "AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAEBAAAABAAIAAAABAAMA";
    let inside = scene(&format!(r#""uri":"data:application/octet-stream;base64,{text}","#), "");
    assert_eq!(scratch.read("b.gltf", inside).unwrap(), model);

    let mut json = scene("", "").into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let length = |bytes: &[u8]| u32::try_from(bytes.len()).unwrap().to_le_bytes();
    let packed = [
        &b"glTF\x02\0\0\0\0\0\0\0"[..],
        &length(&json),
        b"JSON",
        &json,
        &length(&numbers()),
        b"BIN\0",
        &numbers(),
    ]
    .concat();
    assert_eq!(scratch.read("c.glb", &packed).unwrap(), model);
    // A strip and a fan of six corners are four triangles, and lines are none.
    assert_eq!(
        facts(
            &scratch
                .read("d.gltf", scene(r#""uri":"my%20numbers.bin","#, r#","mode":5"#))
                .unwrap()
        )
        .0,
        4
    );
    assert_eq!(
        facts(
            &scratch
                .read("d.gltf", scene(r#""uri":"my%20numbers.bin","#, r#","mode":6"#))
                .unwrap()
        )
        .0,
        4
    );
    let lines = scratch.read("d.gltf", scene(r#""uri":"my%20numbers.bin","#, r#","mode":1"#));
    assert_eq!(lines, Err(Trouble::Empty));
    // Cut off anywhere it is damaged or shown, and nothing worse.
    for at in 0..packed.len() {
        let _ = scratch.read("e.glb", &packed[..at]);
    }
}

#[test]
fn gltf_reads_no_file_but_those_in_its_folder() {
    let scratch = Scratch::new("gltf-outside");
    let folder = scratch.0.join("in");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(scratch.0.join("out.bin"), numbers()).unwrap();
    let outside = [
        "../out.bin",
        "..%2Fout.bin",
        "..%5Cout.bin",
        "https://example.com/a.bin",
        "file:///C:/a.bin",
        "//server/share/a.bin",
        "%5C%5Cserver%5Cshare%5Ca.bin",
        "/a.bin",
        "C:a.bin",
        "",
    ];
    for uri in outside {
        let path = folder.join("a.gltf");
        std::fs::write(&path, scene(&format!(r#""uri":"{uri}","#), "")).unwrap();
        assert!(matches!(model(&path), Err(Trouble::Missing(_))), "{uri}");
    }
    let packed = r#"{"extensionsRequired":["KHR_draco_mesh_compression"]}"#;
    assert_eq!(
        scratch.read("b.gltf", packed),
        Err(Trouble::Packed("KHR_draco_mesh_compression".into()))
    );
    assert_eq!(scratch.read("b.gltf", "[1"), Err(Trouble::Damaged));
}

#[test]
fn a_thing_in_itself_ends() {
    let scratch = Scratch::new("gltf-loop");
    let text = r#"{"scenes":[{"nodes":[0]}],"nodes":[{"children":[0]}]}"#;
    assert_eq!(scratch.read("a.gltf", text), Err(Trouble::TooBig));
    // More corners than there are numbers.
    let text = scene(r#""uri":"n.bin","#, "").replace(r#""count":4"#, r#""count":4000000000000000000"#);
    std::fs::write(scratch.0.join("n.bin"), numbers()).unwrap();
    assert_eq!(scratch.read("a.gltf", text), Err(Trouble::Damaged));
}

#[test]
fn what_it_says_is_heard_as_it_was() {
    let scratch = Scratch::new("said");
    let path = scratch.0.join("a.obj");
    let color = "newmtl a\nKd 0 0 1\n";
    std::fs::write(scratch.0.join("a.mtl"), color).unwrap();
    std::fs::write(
        &path,
        "mtllib a.mtl\nv 0 0 0\nv 2 0 0\nv 2 5 0\nf 1 2 3\nusemtl a\nf 1 3 2\n",
    )
    .unwrap();
    let units: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str()).collect();
    let mut said = Vec::new();
    serve(
        format!("{}\n", serde_json::to_string(&units).unwrap()).as_bytes(),
        &mut said,
    )
    .unwrap();
    let heard = crate::run::heard(said.as_slice()).unwrap().unwrap();
    assert_eq!(heard, model(&path).unwrap());
    assert_eq!(heard.colors, [None, Some([0, 0, 255])]);
    assert!(crate::run::heard(&said[..said.len() - 1]).is_err(), "it ended early");
}
