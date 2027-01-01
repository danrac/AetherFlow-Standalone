//! Opt-in, per-file source color interpretation. Legacy projects retain their
//! original decode path. Profiles transform straight RGB into fixed linear
//! sRGB; compositing, material data roles, and output transforms are separate.
use crate::{
    document::{Document, ProjectItem},
    error, Result,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Mutex, OnceLock},
};

pub const FEATURE: &str = "source-color.v1";
pub const EXT: &str = "org.aetherflow.source-color";
const MAX_ICC: usize = 1024 * 1024;

#[derive(Debug, Default, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Interpretation {
    #[default]
    Legacy,
    Embedded,
    Srgb,
    DisplayP3,
    Rec709,
    Linear709,
    LinearP3,
    Linear2020,
    PreserveRgb,
}
impl Interpretation {
    pub const ALL: [Self; 9] = [
        Self::Legacy,
        Self::Embedded,
        Self::Srgb,
        Self::DisplayP3,
        Self::Rec709,
        Self::Linear709,
        Self::LinearP3,
        Self::Linear2020,
        Self::PreserveRgb,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Legacy => "Legacy (unchanged)",
            Self::Embedded => "Use embedded profile",
            Self::Srgb => "sRGB IEC 61966-2-1",
            Self::DisplayP3 => "Display P3",
            Self::Rec709 => "Rec. 709 (camera transfer)",
            Self::Linear709 => "Linear sRGB / Rec. 709",
            Self::LinearP3 => "Linear Display P3",
            Self::Linear2020 => "Linear Rec. 2020",
            Self::PreserveRgb => "Preserve RGB (no conversion)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    version: u32,
    items: BTreeMap<String, Interpretation>,
}

pub fn eligible(item: &ProjectItem) -> bool {
    item.kind == "image"
        && item
            .path
            .as_ref()
            .and_then(|p| Path::new(p).extension())
            .and_then(|e| e.to_str())
            .is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "tif" | "tiff" | "exr"
                )
            })
}
fn read(doc: &Document) -> Result<Settings> {
    match doc.extensions.get(EXT) {
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|e| error("INVALID_SOURCE_COLOR", EXT, &e.to_string())),
        None => Ok(Settings {
            version: 1,
            items: BTreeMap::new(),
        }),
    }
}
pub fn interpretation(doc: &Document, id: &str) -> Interpretation {
    doc.extensions
        .get(EXT)
        .and_then(|value| value.get("items"))
        .and_then(|items| items.get(id))
        .and_then(|mode| serde_json::from_value(mode.clone()).ok())
        .unwrap_or_default()
}
pub fn validate(doc: &Document) -> Result<()> {
    let settings = read(doc)?;
    if settings.version != 1
        || settings.items.len() > 10000
        || (!settings.items.is_empty() && !doc.required_features.iter().any(|f| f == FEATURE))
        || settings.items.iter().any(|(id, m)| {
            id.is_empty()
                || id.len() > 256
                || *m == Interpretation::Legacy
                || doc
                    .assets
                    .iter()
                    .find(|a| &a.id == id)
                    .is_some_and(|a| !eligible(a))
        })
    {
        return Err(error(
            "INVALID_SOURCE_COLOR",
            EXT,
            "Invalid source interpretation, item kind or missing feature",
        ));
    }
    // Detached settings are retained for the existing clone/filter/restore
    // operations (stable IDs are never reassigned during ordinary edits).
    // They are inert until that exact source item is present.
    Ok(())
}
pub fn set(doc: &mut Document, id: &str, mode: Interpretation) -> Result<()> {
    let item = doc
        .assets
        .iter()
        .find(|a| a.id == id && eligible(a))
        .ok_or_else(|| {
            error(
                "INVALID_SOURCE_COLOR",
                id,
                "Choose a supported file-backed still image",
            )
        })?;
    if mode == Interpretation::Embedded {
        let path = Path::new(item.path.as_deref().unwrap());
        detect(path)?.transform.ok_or_else(|| {
            error(
                "UNSUPPORTED_SOURCE_PROFILE",
                id,
                "No supported embedded color profile; assign a named profile explicitly",
            )
        })?;
    }
    store_mode(doc,id,mode)
}
fn store_mode(doc:&mut Document,id:&str,mode:Interpretation)->Result<()> {
    let mut settings = read(doc)?;
    if mode == Interpretation::Legacy {
        settings.items.remove(id);
    } else {
        settings.items.insert(id.to_owned(), mode);
    }
    if settings.items.is_empty() {
        doc.extensions.remove(EXT);
        doc.required_features.retain(|f| f != FEATURE);
    } else {
        doc.extensions.insert(
            EXT.into(),
            serde_json::to_value(settings)
                .map_err(|e| error("INVALID_SOURCE_COLOR", EXT, &e.to_string()))?,
        );
        crate::editor::feature(doc, FEATURE);
    }
    Ok(())
}

// Fresh prepared imports may preserve an unsupported embedded tag as
// unresolved. resolve() still rejects its pixels until a named override.
pub(crate) fn assign_import_mode(doc:&mut Document,id:&str,mode:Interpretation)->Result<()>{
    if interpretation(doc,id)!=Interpretation::Legacy{return Ok(());}
    if !doc.assets.iter().any(|item|item.id==id&&eligible(item)){return Err(error("INVALID_SOURCE_COLOR",id,"Prepared import is not a supported still"));}
    store_mode(doc,id,mode)
}

// ICC parametric curve: (a*x+b)^g+e above d, c*x+f below d.
// The shader uses the identical layout. Signed extension is intentional; it
// preserves negative working values and does not clamp scene-linear HDR.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    matrix: [[f32; 4]; 3],
    curves: [[f32; 4]; 6],
}
const IDENTITY: [[f32; 4]; 3] = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
const SRGB_CURVE: [[f32; 4]; 2] = [
    [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92],
    [0.04045, 0., 0., 0.],
];
const REC709_CURVE: [[f32; 4]; 2] = [
    [1. / 0.45, 1. / 1.099, 0.099 / 1.099, 1. / 4.5],
    [0.081, 0., 0., 0.],
];
const LINEAR: [[f32; 4]; 2] = [[1., 1., 0., 1.], [0., 0., 0., 0.]];
const P3_TO_709: [[f32; 4]; 3] = [
    [1.224940176, -0.224940176, 0., 0.],
    [-0.042056955, 1.042056955, 0., 0.],
    [-0.019637554, -0.078636046, 1.0982736, 0.],
];
const BT2020_TO_709: [[f32; 4]; 3] = [
    [1.660491002, -0.587641139, -0.072849863, 0.],
    [-0.124550475, 1.132899897, -0.008349423, 0.],
    [-0.018150763, -0.100578898, 1.118729661, 0.],
];
impl Transform {
    fn named(matrix: [[f32; 4]; 3], curve: [[f32; 4]; 2]) -> Self {
        Self {
            matrix,
            curves: [curve[0], curve[1], curve[0], curve[1], curve[0], curve[1]],
        }
    }
    pub fn from_mode(mode: Interpretation) -> Option<Self> {
        Some(match mode {
            Interpretation::Legacy | Interpretation::Embedded => return None,
            Interpretation::Srgb => Self::named(IDENTITY, SRGB_CURVE),
            Interpretation::DisplayP3 => Self::named(P3_TO_709, SRGB_CURVE),
            Interpretation::Rec709 => Self::named(IDENTITY, REC709_CURVE),
            Interpretation::Linear709 | Interpretation::PreserveRgb => {
                Self::named(IDENTITY, LINEAR)
            }
            Interpretation::LinearP3 => Self::named(P3_TO_709, LINEAR),
            Interpretation::Linear2020 => Self::named(BT2020_TO_709, LINEAR),
        })
    }
    pub fn uniform_bytes(self) -> Vec<u8> {
        self.matrix
            .iter()
            .chain(self.curves.iter())
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect()
    }
    pub fn key(self) -> String {
        // Complete bit identity, not a lossy name or hash.
        self.matrix
            .iter()
            .chain(self.curves.iter())
            .flatten()
            .map(|v| format!("{:08x}", v.to_bits()))
            .collect()
    }
    pub(crate) fn oracle(self, rgb: [f32; 3]) -> [f32; 3] {
        let decoded: [f32; 3] = std::array::from_fn(|i| {
            let x = rgb[i].abs();
            let [g, a, b, c] = self.curves[i * 2];
            let [d, e, f, _] = self.curves[i * 2 + 1];
            let y = if x < d {
                c * x + f
            } else {
                (a * x + b).max(0.).powf(g) + e
            };
            rgb[i].signum() * y
        });
        std::array::from_fn(|i| (0..3).map(|j| self.matrix[i][j] * decoded[j]).sum())
    }
}
pub fn uniform_bytes(transform: Option<Transform>) -> Vec<u8> {
    transform
        .unwrap_or_else(|| Transform::named(IDENTITY, LINEAR))
        .uniform_bytes()
}

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum MetadataState{Absent,Recognized,Unsupported}
#[derive(Debug, Clone)]
pub struct Detected {
    pub label: String,
    pub transform: Option<Transform>,
    pub metadata:MetadataState,
}
impl Detected {
    fn absent(label:impl Into<String>)->Self{Self{label:label.into(),transform:None,metadata:MetadataState::Absent}}
    fn unsupported(label:impl Into<String>)->Self{Self{label:label.into(),transform:None,metadata:MetadataState::Unsupported}}
    fn embedded(label:impl Into<String>,transform:Option<Transform>)->Self{
        Self{label:label.into(),metadata:if transform.is_some(){MetadataState::Recognized}else{MetadataState::Unsupported},transform}
    }
}
/// Bounded EXIF TIFF-directory parser: A001=1 is sRGB. Other explicit or
/// malformed declarations are unresolved; no guessed color metadata.
pub(crate) fn exif_color_state(data:&[u8])->MetadataState{
    fn parse(data:&[u8])->Option<MetadataState>{
        let d=data.strip_prefix(b"Exif\0\0").unwrap_or(data);
        let little=match d.get(..2)?{b"II"=>true,b"MM"=>false,_=>return None};
        let u16at=|i:usize|{let a:[u8;2]=d.get(i..i.checked_add(2)?)?.try_into().ok()?;Some(if little{u16::from_le_bytes(a)}else{u16::from_be_bytes(a)})};
        let u32at=|i:usize|{let a:[u8;4]=d.get(i..i.checked_add(4)?)?.try_into().ok()?;Some(if little{u32::from_le_bytes(a)}else{u32::from_be_bytes(a)})};
        if u16at(2)?!=42{return None;}
        let mut directory=usize::try_from(u32at(4)?).ok()?;let mut color=None;
        for depth in 0..2{
            let count=u16at(directory)? as usize;if count>1024{return None;}
            let mut next=None;
            for i in 0..count{let at=directory.checked_add(2+i*12)?;let tag=u16at(at)?;let kind=u16at(at+2)?;let len=u32at(at+4)?;
                if tag==0xa001{
                    if kind!=3||len!=1{return None;}let value=u16at(at+8)?;
                    if color.is_some_and(|v|v!=value){return None;}color=Some(value);
                }else if tag==0x8769{
                    if kind!=4||len!=1{return None;}next=Some(usize::try_from(u32at(at+8)?).ok()?);
                }
            }
            if let Some(n)=next{if n==directory||depth==1{return None;}directory=n;}else{break;}
        }
        Some(match color{Some(1)=>MetadataState::Recognized,Some(_)=>MetadataState::Unsupported,None=>MetadataState::Absent})
    }
    if data.len()>MAX_ICC{return MetadataState::Unsupported;}parse(data).unwrap_or(MetadataState::Unsupported)
}

fn be_u32(data: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(p..p + 4)?.try_into().ok()?))
}
fn be_u16(data: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(p..p + 2)?.try_into().ok()?))
}
fn fixed(data: &[u8], p: usize) -> Option<f64> {
    Some((be_u32(data, p)? as i32) as f64 / 65536.)
}
fn parse_curve(data: &[u8]) -> Option<[[f32; 4]; 2]> {
    let result = match data.get(..4)? {
        b"curv" => match be_u32(data, 8)? {
            0 => LINEAR,
            1 => [
                [f32::from(be_u16(data, 12)?) / 256., 1., 0., 1.],
                [0., 0., 0., 0.],
            ],
            count @ 256..=4096 => {
                // Recognize only a sampled standard sRGB curve, by every
                // sample (never by profile label). One 16-bit code tolerance
                // admits quantized ICC tables such as the system sRGB profile.
                // Other sampled curves require a separate sampled-TRC path.
                for i in 0..count {
                    let v = f64::from(be_u16(data, 12 + 2 * i as usize)?) / 65535.0;
                    let x = f64::from(i) / f64::from(count - 1);
                    let expected = if x <= 0.04045 {
                        x / 12.92
                    } else {
                        ((x + 0.055) / 1.055).powf(2.4)
                    };
                    if (v - expected).abs() > 1.0 / 65535.0 {
                        return None;
                    }
                }
                SRGB_CURVE
            }
            _ => return None,
        },
        b"para" => {
            let kind = be_u16(data, 8)?;
            let g = fixed(data, 12)? as f32;
            if kind == 0 {
                [[g, 1., 0., 1.], [0., 0., 0., 0.]]
            } else if matches!(kind, 3 | 4) {
                let a = fixed(data, 16)? as f32;
                let b = fixed(data, 20)? as f32;
                let c = fixed(data, 24)? as f32;
                let d = fixed(data, 28)? as f32;
                let (e, f) = if kind == 4 {
                    (fixed(data, 32)? as f32, fixed(data, 36)? as f32)
                } else {
                    (0., 0.)
                };
                [[g, a, b, c], [d, e, f, 0.]]
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let [g, a, b, c] = result[0];
    let [d, e, f, _] = result[1];
    // Monotone bounded curve, nonnegative high base and a continuous join.
    if !(0.1..=8.).contains(&g)
        || !(0.001..=8.).contains(&a)
        || b.abs() > 4.
        || !(0.0..=8.0).contains(&c)
        || !(0.0..=1.0).contains(&d)
        || e.abs() > 1.
        || f.abs() > 1.
        || a * d + b < -0.0001
        || (d > 0. && ((a * d + b).max(0.).powf(g) + e - (c * d + f)).abs() > 0.005)
    {
        return None;
    }
    Some(result)
}

/// Bounded RGB matrix + parametric TRC ICC subset (XYZ D50 PCS only).
/// A2B/B2A/mAB/mBA and CMYK/gray/Lab profiles are explicitly unsupported.
pub fn parse_matrix_icc(data: &[u8]) -> Option<Transform> {
    if data.len() < 132
        || data.len() > MAX_ICC
        || data.get(36..40)? != b"acsp"
        || data.get(16..20)? != b"RGB "
        || data.get(20..24)? != b"XYZ "
        || !matches!(data[8], 2 | 4)
    {
        return None;
    }
    let declared = be_u32(data, 0)? as usize;
    if declared < 132 || declared > data.len() {
        return None;
    }
    let data = &data[..declared];
    let count = be_u32(data, 128)? as usize;
    if count > 128 || 132 + count * 12 > data.len() {
        return None;
    }
    let mut tags = BTreeMap::new();
    for i in 0..count {
        let p = 132 + i * 12;
        let key = data.get(p..p + 4)?;
        if key.starts_with(b"A2B")
            || key.starts_with(b"B2A")
            || key.starts_with(b"D2B")
            || key.starts_with(b"B2D")
        {
            return None;
        }
        let offset = be_u32(data, p + 4)? as usize;
        let size = be_u32(data, p + 8)? as usize;
        if offset < 132 + count * 12 || offset % 4 != 0 || size < 8 {
            return None;
        }
        let value = data.get(offset..offset.checked_add(size)?)?;
        if tags.insert(key, value).is_some() {
            return None;
        }
    }
    let xyz = |tag: &[u8]| -> Option<[f64; 3]> {
        let v = tags.get(tag)?;
        if v.get(..4)? != b"XYZ " {
            return None;
        }
        let xyz = [fixed(v, 8)?, fixed(v, 12)?, fixed(v, 16)?];
        xyz.iter().all(|v| v.abs() <= 4.).then_some(xyz)
    };
    let cols = [xyz(b"rXYZ")?, xyz(b"gXYZ")?, xyz(b"bXYZ")?];
    // D50 PCS matrix -> D65 XYZ (Bradford) -> linear sRGB, per ICC PCS
    // semantics; no display/profile claims for unsupported profiles.
    const D50_TO_D65: [[f64; 3]; 3] = [
        [0.955473421488075, -0.0230984549487647, 0.0632592432005707],
        [-0.0283697093338637, 1.00999539808130, 0.0210414411919173],
        [0.0123140148644819, -0.0205076492988989, 1.33036592624212],
    ];
    const XYZ_TO_709: [[f64; 3]; 3] = [
        [3.2409699419, -1.5373831776, -0.4986107603],
        [-0.9692436363, 1.8759675015, 0.0415550574],
        [0.0556300797, -0.2039769589, 1.0569715142],
    ];
    let matrix: [[f32; 4]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            if j == 3 {
                0.
            } else {
                (0..3)
                    .map(|k| {
                        XYZ_TO_709[i][k]
                            * (0..3).map(|n| D50_TO_D65[k][n] * cols[j][n]).sum::<f64>()
                    })
                    .sum::<f64>() as f32
            }
        })
    });
    if matrix
        .iter()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > 16.)
    {
        return None;
    }
    let det = matrix[0][0] * (matrix[1][1] * matrix[2][2] - matrix[1][2] * matrix[2][1])
        - matrix[0][1] * (matrix[1][0] * matrix[2][2] - matrix[1][2] * matrix[2][0])
        + matrix[0][2] * (matrix[1][0] * matrix[2][1] - matrix[1][1] * matrix[2][0]);
    if det.abs() < 0.0001 {
        return None;
    }
    let r = parse_curve(tags.get(&b"rTRC"[..])?)?;
    let g = parse_curve(tags.get(&b"gTRC"[..])?)?;
    let b = parse_curve(tags.get(&b"bTRC"[..])?)?;
    Some(Transform {
        matrix,
        curves: [r[0], r[1], g[0], g[1], b[0], b[1]],
    })
}

fn inspect(path: &Path) -> Result<Detected> {
    use image::ImageDecoder;
    if std::fs::metadata(path)
        .map_err(|e| error("MEDIA_ERROR", EXT, &e.to_string()))?
        .len()
        > 128 * 1024 * 1024
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            EXT,
            "Profile metadata source exceeds the bounded decoder limit",
        ));
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "tif" | "tiff" | "exr"
    ) {
        return Err(error(
            "UNSUPPORTED_SOURCE_PROFILE",
            EXT,
            "Only supported native still images allow profile interpretation",
        ));
    }
    if ext == "exr" {
        use crate::color_finishing::{self, OutputProfile};
        let metadata = exr::meta::MetaData::read_from_file(path, false)
            .map_err(|e| error("MEDIA_ERROR", EXT, &e.to_string()))?;
        if metadata.headers.len() != 1 {
            return Ok(Detected::unsupported("Multipart EXR · embedded color unsupported"));
        }
        if let Some(actual) = metadata.headers[0].shared_attributes.chromaticities {
            for (output, input) in [
                (OutputProfile::Linear709, Interpretation::Linear709),
                (OutputProfile::LinearP3, Interpretation::LinearP3),
                (OutputProfile::Linear2020, Interpretation::Linear2020),
            ] {
                let expected = color_finishing::exr_chromaticities(output).unwrap();
                let components = |c: exr::meta::attribute::Chromaticities| {
                    [
                        c.red.0, c.red.1, c.green.0, c.green.1, c.blue.0, c.blue.1, c.white.0,
                        c.white.1,
                    ]
                };
                if components(actual)
                    .into_iter()
                    .zip(components(expected))
                    .all(|(a, b)| a.is_finite() && (a - b).abs() < 0.0001)
                {
                    return Ok(Detected::embedded(format!("EXR chromaticities · {}",input.label()),Transform::from_mode(input)));
                }
            }
            return Ok(Detected::unsupported("EXR chromaticities (unsupported gamut/white point)"));
        }
        return Ok(Detected::absent("EXR without explicit chromaticities · assign linear profile"));
    }
    // Read TIFF color tags through the pinned TIFF codec directly. The
    // image-wrapper decoder restricts metadata allocation to pixel-buffer
    // size, which can silently lose valid ICC profiles in very small stills.
    if matches!(ext.as_str(),"tif"|"tiff") {
        use tiff::{decoder::{Decoder,Limits},tags::Tag};
        let fail=|e:tiff::TiffError|error("MEDIA_ERROR",EXT,&e.to_string());
        let file=std::fs::File::open(path).map_err(|e|error("MEDIA_ERROR",EXT,&e.to_string()))?;
        let mut limits=Limits::default();
        limits.ifd_value_size=MAX_ICC;limits.decoding_buffer_size=MAX_ICC;limits.intermediate_buffer_size=MAX_ICC;
        let mut decoder=Decoder::new(std::io::BufReader::new(file)).map_err(fail)?.with_limits(limits);
        if decoder.more_images() {return Ok(Detected::unsupported("Multiple TIFF directories · assign source profile"));}
        let (w,h)=decoder.dimensions().map_err(fail)?;
        if w>8192||h>8192{return Err(error("LIMIT_EXCEEDED",EXT,"Profile metadata source exceeds the bounded image dimensions"));}
        if let Some(v)=decoder.find_tag(Tag::IccProfile).map_err(fail)? {
            let icc=v.into_u8_vec().map_err(fail)?;
            let transform=parse_matrix_icc(&icc);
            return Ok(Detected::embedded(if transform.is_some(){"Embedded RGB matrix/TRC ICC"}else{"Embedded ICC (unsupported profile)"},transform));
        }
        for code in [301u16,318,319,532,0xa001,0x8769]{
            if decoder.find_tag(Tag::from_u16_exhaustive(code)).map_err(fail)?.is_some(){
                return Ok(Detected::unsupported("TIFF colorimetry/EXIF (unsupported; assign a profile)"));
            }
        }
        return Ok(Detected::absent("TIFF without embedded color profile · assign profile"));
    }
    let map_err = |e: image::ImageError| error("MEDIA_ERROR", EXT, &e.to_string());
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| error("MEDIA_ERROR", EXT, &e.to_string()))?
        .with_guessed_format()
        .map_err(|e| error("MEDIA_ERROR", EXT, &e.to_string()))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(map_err)?;
    if let Some(icc) = decoder.icc_profile().map_err(map_err)? {
        let transform = parse_matrix_icc(&icc);
        return Ok(Detected::embedded(if transform.is_some(){"Embedded RGB matrix/TRC ICC"}else{"Embedded ICC (unsupported profile)"},transform));
    }
    // PNG's explicit sRGB chunk is defined by the PNG standard. Do not
    // treat arbitrary gAMA or cHRM tags as sRGB and do not assume a profile.
    if ext == "png" {
        let file =
            std::fs::File::open(path).map_err(|e| error("MEDIA_ERROR", EXT, &e.to_string()))?;
        let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_limits(png::Limits { bytes: MAX_ICC });
        let png = decoder
            .read_info()
            .map_err(|e| error("MEDIA_ERROR", EXT, &e.to_string()))?;
        let info = png.info();
        if info.coding_independent_code_points.is_some(){return Ok(Detected::unsupported("PNG cICP (unsupported; assign a profile)"));}
        if info.srgb.is_some() {
            return Ok(Detected::embedded("Embedded PNG sRGB",Transform::from_mode(Interpretation::Srgb)));
        }
        if info.source_gamma.is_some() || info.source_chromaticities.is_some() {
            return Ok(Detected::unsupported("PNG gamma/chromaticities (unsupported; assign a profile)"));
        }
    }
    if let Some(exif)=decoder.exif_metadata().map_err(map_err)?{
        match exif_color_state(&exif){
            MetadataState::Recognized=>return Ok(Detected::embedded("Embedded EXIF sRGB",Transform::from_mode(Interpretation::Srgb))),
            MetadataState::Unsupported=>return Ok(Detected::unsupported("EXIF color profile (unresolved; assign a profile)")),
            MetadataState::Absent=>{},
        }
    }
    Ok(Detected::absent("No recognised embedded profile; assign explicitly"))
}
pub fn detect(path: &Path) -> Result<Detected> {
    static CACHE: OnceLock<Mutex<Vec<(String, Detected)>>> = OnceLock::new();
    let key = crate::media::gpu_source_cache_key(path)?;
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Some((_, result)) = cache
        .lock()
        .map_err(|_| error("MEDIA_ERROR", EXT, "Profile cache poisoned"))?
        .iter()
        .find(|(k, _)| k == &key)
    {
        return Ok(result.clone());
    }
    let result = inspect(path)?;
    if crate::media::gpu_source_cache_key(path)? != key {
        return Err(error(
            "MEDIA_CHANGED_DURING_DECODE",
            EXT,
            "Source changed while reading color metadata",
        ));
    }
    let mut cache = cache
        .lock()
        .map_err(|_| error("MEDIA_ERROR", EXT, "Profile cache poisoned"))?;
    if cache.len() >= 64 {
        cache.remove(0);
    }
    cache.push((key, result.clone()));
    Ok(result)
}
pub fn resolve(doc: &Document, item: &ProjectItem) -> Result<Option<Transform>> {
    let mode = interpretation(doc, &item.id);
    if mode == Interpretation::Legacy {
        return Ok(None);
    }
    if !eligible(item) {
        return Err(error(
            "UNSUPPORTED_SOURCE_PROFILE",
            &item.id,
            "Unsupported source type",
        ));
    }
    if mode == Interpretation::Embedded {
        return detect(Path::new(item.path.as_deref().unwrap()))?
            .transform
            .map(Some)
            .ok_or_else(|| {
                error(
                    "UNSUPPORTED_SOURCE_PROFILE",
                    &item.id,
                    "Embedded profile unavailable/unsupported; assign a supported profile",
                )
            });
    }
    Ok(Transform::from_mode(mode))
}

pub fn decode_for_item(
    doc: &Document,
    item: &ProjectItem,
    cancelled: &dyn Fn() -> bool,
) -> Result<(std::sync::Arc<crate::gpu_media::DecodedRaster>, String)> {
    let path = Path::new(
        item.path
            .as_deref()
            .ok_or_else(|| error("MEDIA_ERROR", &item.id, "source path missing"))?,
    );
    let (decoded, key) = crate::media::decode_gpu_source_with_key_cancelable(path, cancelled)?;
    let Some(transform) = resolve(doc, item)? else {
        return Ok((decoded, key));
    };
    if cancelled() {
        return Err(error(
            "CANCELLED",
            &item.id,
            "Source interpretation cancelled",
        ));
    }
    if crate::media::gpu_source_cache_key(path)? != key {
        return Err(error(
            "MEDIA_CHANGED_DURING_DECODE",
            &item.id,
            "Source changed while interpreting its profile",
        ));
    }
    let mut native = decoded.as_ref().clone(); // raw bytes remain Arc shared
    native.source_color = Some(transform);
    Ok((std::sync::Arc::new(native), key))
}

/// Delete an item's opt-in setting as part of the existing project deletion.
pub fn remove(doc: &mut Document, id: &str) {
    if let Ok(mut settings) = read(doc) {
        if settings.items.remove(id).is_none() {
            return;
        }
        if settings.items.is_empty() {
            doc.extensions.remove(EXT);
            doc.required_features.retain(|f| f != FEATURE);
        } else if let Ok(value) = serde_json::to_value(settings) {
            doc.extensions.insert(EXT.into(), value);
        }
    }
}

/// CPU reference oracle only. Production and item preview run the resident
/// packed-sample shader. This independently samples premultiplied linear data
/// at the same bounded still-image extent; no CPU fallback is introduced.
pub(crate) fn reference_raster(
    doc: &Document,
    item: &ProjectItem,
    time: crate::document::Time,
    object: Option<&crate::document::ObjectTransform>,
) -> Result<std::sync::Arc<crate::media::Raster>> {
    if item.kind=="video"&&crate::video_input_color::explicit(doc,&item.id){return Err(error("GPU_REQUIRED",&item.id,"Explicit raw video color interpretation requires native GPU source conversion"));}
    if interpretation(doc, &item.id) == Interpretation::Legacy {
        return crate::media::raster_object(item, time, object);
    }
    let (raw, _) = decode_for_item(doc, item, &|| false)?;
    let transform = raw.source_color.ok_or_else(|| {
        error(
            "INVALID_SOURCE_COLOR",
            &item.id,
            "Missing interpreted transform",
        )
    })?;
    let source_pixel = |x: i32, y: i32| -> [f32; 4] {
        let x = x.clamp(0, raw.width as i32 - 1) as usize;
        let y = y.clamp(0, raw.height as i32 - 1) as usize;
        let index = (y * raw.width as usize + x) * raw.channels as usize;
        let comp = |channel: usize| {
            let i = (index + channel) * (raw.sample_bits / 8) as usize;
            match raw.sample_bits {
                8 => f32::from(raw.bytes[i]) / 255.,
                16 => {
                    f32::from(u16::from_le_bytes(raw.bytes[i..i + 2].try_into().unwrap())) / 65535.
                }
                _ => f32::from_le_bytes(raw.bytes[i..i + 4].try_into().unwrap()),
            }
        };
        let mut rgb = if raw.channels >= 3 {
            [comp(0), comp(1), comp(2)]
        } else {
            [comp(0); 3]
        };
        if matches!(
            raw.channel_order,
            crate::gpu_media::ChannelOrder::Bgr | crate::gpu_media::ChannelOrder::Bgra
        ) {
            rgb.swap(0, 2);
        }
        let mut a = if matches!(raw.channels, 2 | 4) {
            comp(raw.channels as usize - 1).clamp(0., 1.)
        } else {
            1.
        };
        if raw.alpha_mode == crate::gpu_media::AlphaMode::Opaque {
            a = 1.;
        }
        if raw.alpha_mode == crate::gpu_media::AlphaMode::Premultiplied {
            rgb = if a > 0. { rgb.map(|v| v / a) } else { [0.; 3] };
        }
        let rgb = transform.oracle(rgb);
        [rgb[0] * a, rgb[1] * a, rgb[2] * a, a]
    };
    let [width, height] =
        crate::gpu_particle_pixels::legacy_thumbnail_dimensions(raw.width, raw.height)
            .ok_or_else(|| error("INVALID_IMAGE", &item.id, "Invalid source dimensions"))?;
    let mut linear = Vec::with_capacity((width * height) as usize);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let sx = (x as f64 + 0.5) * raw.width as f64 / width as f64 - 0.5;
            let sy = (y as f64 + 0.5) * raw.height as f64 / height as f64 - 0.5;
            let x0 = sx.floor() as i32;
            let y0 = sy.floor() as i32;
            let fx = (sx - sx.floor()) as f32;
            let fy = (sy - sy.floor()) as f32;
            let [a, b, c, d] = [
                source_pixel(x0, y0),
                source_pixel(x0 + 1, y0),
                source_pixel(x0, y0 + 1),
                source_pixel(x0 + 1, y0 + 1),
            ];
            let p: [f32; 4] = std::array::from_fn(|i| {
                (a[i] * (1. - fx) + b[i] * fx) * (1. - fy) + (c[i] * (1. - fx) + d[i] * fx) * fy
            });
            if p.iter().any(|v| !v.is_finite()) {
                return Err(error(
                    "INVALID_MEDIA_SAMPLE",
                    &item.id,
                    "Nonfinite profile sample",
                ));
            }
            let straight = if p[3] > 0. {
                [p[0] / p[3], p[1] / p[3], p[2] / p[3], p[3]]
            } else {
                [0.; 4]
            };
            for value in &straight[..3] {
                let v = value.clamp(0., 1.);
                let encoded = if v <= 0.0031308 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                };
                rgba.push((encoded * 255.).round() as u8);
            }
            rgba.push((p[3].clamp(0., 1.) * 255.).round() as u8);
            linear.push(straight);
        }
    }
    Ok(std::sync::Arc::new(crate::media::Raster {
        width,
        height,
        rgba,
        linear: Some(linear),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Time, editor, render};
    fn near(actual: [f32; 4], expected: [f32; 4], epsilon: f32) {
        for (a, b) in actual.into_iter().zip(expected) {
            assert!((a - b).abs() < epsilon, "{actual:?} != {expected:?}");
        }
    }
    fn root() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "afs-source-profile-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }
    // Independent synthetic ICC matrix + parametric sRGB TRC fixture. P3
    // colorants in D50 PCS (rounded s15Fixed16). Not a copied vendor profile.
    fn p3_icc() -> Vec<u8> {
        fn fixed(v: f64) -> [u8; 4] {
            ((v * 65536.).round() as i32).to_be_bytes()
        }
        fn xyz(v: [f64; 3]) -> Vec<u8> {
            let mut out = b"XYZ ".to_vec();
            out.extend([0; 4]);
            for value in v {
                out.extend(fixed(value));
            }
            out
        }
        let mut trc = b"para".to_vec();
        trc.extend([0; 4]);
        trc.extend(3u16.to_be_bytes());
        trc.extend([0; 2]);
        for val in [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045] {
            trc.extend(fixed(val));
        }
        let mut tags = vec![
            (*b"rXYZ", xyz([0.515102, 0.241182, -0.00104941])),
            (*b"gXYZ", xyz([0.291965, 0.692236, 0.0418818])),
            (*b"bXYZ", xyz([0.157153, 0.0665819, 0.784378])),
            (*b"rTRC", trc.clone()),
            (*b"gTRC", trc.clone()),
            (*b"bTRC", trc),
        ];
        let mut out = vec![0; 132 + tags.len() * 12];
        out[8] = 4;
        out[12..16].copy_from_slice(b"mntr");
        out[16..20].copy_from_slice(b"RGB ");
        out[20..24].copy_from_slice(b"XYZ ");
        out[36..40].copy_from_slice(b"acsp");
        out[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
        for (i, (sig, data)) in tags.drain(..).enumerate() {
            let offset = out.len();
            let p = 132 + i * 12;
            out[p..p + 4].copy_from_slice(&sig);
            out[p + 4..p + 8].copy_from_slice(&(offset as u32).to_be_bytes());
            out[p + 8..p + 12].copy_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend(data);
            while out.len() % 4 != 0 {
                out.push(0);
            }
        }
        let len = out.len() as u32;
        out[..4].copy_from_slice(&len.to_be_bytes());
        out
    }
    fn fixture(path: &Path, icc: Option<Vec<u8>>) -> (Document, String) {
        let file = std::fs::File::create(path).unwrap();
        let mut info = png::Info::with_size(4, 1);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Sixteen;
        info.icc_profile = icc.map(std::borrow::Cow::Owned);
        let bytes = [
            52428u16, 26214, 13107, 32768, 65535, 0, 0, 65535, 32768, 32768, 65535, 65535, 32768,
            32768, 65535, 0,
        ]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
        png::Encoder::with_info(file, info)
            .unwrap()
            .write_header()
            .unwrap()
            .write_image_data(&bytes)
            .unwrap();
        let item = crate::media::import(
            path,
            &path.parent().unwrap().join("Media"),
            "profile-plate".into(),
        )
        .unwrap();
        let id = item.id.clone();
        let mut doc = editor::blank();
        doc.composition_mut().width = 4;
        doc.composition_mut().height = 1;
        let layer = &mut doc.composition_mut().layers[0];
        layer.source = Some(id.clone());
        layer.position = [0., 0.];
        layer.size = [4., 1.];
        layer.tracks.clear();
        layer.effects.clear();
        layer.opacity = 1.;
        doc.assets.push(item);
        editor::feature(&mut doc, "project-items.v1");
        editor::feature(&mut doc, "media-sources.v1");
        crate::precision::set(&mut doc, 32).unwrap();
        doc.validate().unwrap();
        (doc, id)
    }
    #[test]
    fn known_vectors_and_icc_refusal() {
        let p3 = Transform::from_mode(Interpretation::DisplayP3)
            .unwrap()
            .oracle([0.8, 0.4, 0.2]);
        near(
            [p3[0], p3[1], p3[2], 1.],
            [0.70976494, 0.11306122, 0.01405216, 1.],
            0.000004,
        );
        let s = Transform::from_mode(Interpretation::Srgb)
            .unwrap()
            .oracle([0.8, 0.4, 0.2]);
        near(
            [s[0], s[1], s[2], 1.],
            [0.60382734, 0.13286832, 0.03310477, 1.],
            0.000004,
        );
        let red = Transform::from_mode(Interpretation::DisplayP3)
            .unwrap()
            .oracle([1., 0., 0.]);
        near(
            [red[0], red[1], red[2], 1.],
            [1.2249402, -0.04205696, -0.01963755, 1.],
            0.000004,
        );
        let rec = Transform::from_mode(Interpretation::Rec709)
            .unwrap()
            .oracle([0.5; 3]);
        assert!((rec[0] - 0.2595894).abs() < 0.000005);
        let icc = p3_icc();
        let actual = parse_matrix_icc(&icc).unwrap().oracle([0.8, 0.4, 0.2]);
        near(
            [actual[0], actual[1], actual[2], 1.],
            [0.70976494, 0.11306122, 0.01405216, 1.],
            0.00012,
        );
        let mut cmyk = icc.clone();
        cmyk[16..20].copy_from_slice(b"CMYK");
        assert!(parse_matrix_icc(&cmyk).is_none());
        let mut lut = icc.clone();
        lut[132..136].copy_from_slice(b"A2B0");
        assert!(parse_matrix_icc(&lut).is_none());
        assert!(parse_matrix_icc(&icc[..icc.len() - 1]).is_none());
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn system_standard_rgb_matrix_profiles_are_recognized_by_tag_data() {
        let root = Path::new("/System/Library/ColorSync/Profiles");
        for (name, expected) in [
            ("Display P3.icc", [0.70976494, 0.11306122, 0.01405216, 1.]),
            ("sRGB Profile.icc", [0.60382734, 0.13286832, 0.03310477, 1.]),
        ] {
            let bytes = std::fs::read(root.join(name)).unwrap();
            let t =
                parse_matrix_icc(&bytes).expect("system standard RGB profile should be supported");
            let value = t.oracle([0.8, 0.4, 0.2]);
            near([value[0], value[1], value[2], 1.], expected, 0.0005);
        }
    }

    #[test]
    fn per_source_settings_detected_override_history_and_legacy() {
        use crate::session::{Command, Session};
        let root = root();
        let (legacy, id) = fixture(&root.join("p3.png"), Some(p3_icc()));
        let item = legacy.assets.iter().find(|i| i.id == id).unwrap();
        let detected = detect(Path::new(item.path.as_deref().unwrap())).unwrap();
        assert!(detected.transform.is_some(), "{}", detected.label);
        let before = legacy.serialize().unwrap();
        assert_eq!(interpretation(&legacy, &id), Interpretation::Legacy);
        let old = reference_raster(&legacy, item, Time::new(0, 1).unwrap(), None).unwrap();
        let mut managed = legacy.clone();
        set(&mut managed, &id, Interpretation::Embedded).unwrap();
        let raster = reference_raster(&managed, item, Time::new(0, 1).unwrap(), None).unwrap();
        near(
            raster.linear.as_ref().unwrap()[0],
            [0.70976494, 0.11306122, 0.01405216, 32768. / 65535.],
            0.00012,
        );
        assert_ne!(raster.linear, old.linear);
        assert_eq!(
            Document::parse(&managed.serialize().unwrap()).unwrap(),
            managed
        );
        let mut session = Session::new(legacy.clone()).unwrap();
        session
            .apply(
                0,
                &[Command::ReplaceDocument {
                    document: managed.clone(),
                }],
            )
            .unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document.serialize().unwrap(), before);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, managed);
        set(&mut managed, &id, Interpretation::Legacy).unwrap();
        assert_eq!(managed.serialize().unwrap(), before);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "explicit native GPU source profile fixture"]
    fn native_profiled_source_preview_mesh_numeric_precision_and_roundtrip() {
        use crate::gpu_mesh_textures::{self as mesh, Interpretation as Role};
        let root = root();
        let (legacy, id) = fixture(&root.join("p3.png"), Some(p3_icc()));
        let time = Time::new(0, 1).unwrap();
        let mut managed = legacy.clone();
        let gpu = |d: &Document| {
            crate::render::reset_cpu_pixel_path_counters();
            let frame = render::at_time_gpu_cancelable(d, time, &|| false).unwrap();
            let image = frame.readback_image().unwrap();
            assert_eq!(
                crate::render::cpu_pixel_path_counters(),
                crate::render::CpuPixelPathCounters::default()
            );
            (frame, image)
        };
        let (_, old) = gpu(&legacy);
        set(&mut managed, &id, Interpretation::DisplayP3).unwrap();
        let (frame, image) = gpu(&managed);
        let a = 32768. / 65535.;
        near(
            image.pixels[0],
            [0.70976494 * a, 0.11306122 * a, 0.01405216 * a, a],
            0.00002,
        );
        near(
            image.pixels[1],
            [1.2249402, -0.04205696, -0.01963755, 1.],
            0.00002,
        );
        assert_eq!(image.pixels[3], [0.; 4]);
        assert_ne!(old.pixels, image.pixels);
        let reopened = Document::parse(&managed.serialize().unwrap()).unwrap();
        assert_eq!(gpu(&reopened).1.pixels, image.pixels);
        let item = managed.assets.iter().find(|i| i.id == id).unwrap();
        let (raw, key) = decode_for_item(&managed, item, &|| false).unwrap();
        let color = mesh::upload_decoded_cached(&key, &raw, Role::Color, true)
            .unwrap()
            .readback_level(0)
            .unwrap();
        near(color[0], image.pixels[0], 0.00002);
        let data = mesh::upload_decoded_cached(&key, &raw, Role::NumericData, true)
            .unwrap()
            .readback_level(0)
            .unwrap();
        near(data[2], [a, a, 1., 1.], 0.000002);
        for bits in [8, 16] {
            let mut q = managed.clone();
            crate::precision::set(&mut q, bits).unwrap();
            let im = gpu(&q).1;
            near(im.pixels[1], [1., 0., 0., 1.], 0.00001);
        }
        for (mode, expected) in [
            (Interpretation::PreserveRgb, [0.8, 0.4, 0.2]),
            (Interpretation::Linear709, [0.8, 0.4, 0.2]),
            (Interpretation::Srgb, [0.60382734, 0.13286832, 0.03310477]),
            (Interpretation::Rec709, [0.63993782, 0.17298416, 0.05542668]),
            (
                Interpretation::Linear2020,
                [1.07876637, 0.35184969, 0.16899376],
            ),
        ] {
            set(&mut managed, &id, mode).unwrap();
            near(
                gpu(&managed).1.pixels[0],
                [expected[0] * a, expected[1] * a, expected[2] * a, a],
                0.00002,
            );
        }
        set(&mut managed, &id, Interpretation::Embedded).unwrap();
        near(
            gpu(&managed).1.pixels[0],
            [0.70976494 * a, 0.11306122 * a, 0.01405216 * a, a],
            0.00012,
        );
        set(&mut managed, &id, Interpretation::Legacy).unwrap();
        assert_eq!(gpu(&managed).1.pixels, old.pixels);
        let stop = std::sync::atomic::AtomicBool::new(false);
        // EXR export remains fixed linear sRGB; its file metadata has not been
        // upgraded. Verify actual signed straight samples, not a profile tag.
        let exr =
            crate::export::gpu_image_bytes(&frame, crate::export::ImageFormat::Exr32, None, &stop)
                .unwrap();
        let exr_path = root.join("managed.exr");
        std::fs::write(&exr_path, exr).unwrap();
        let decoded = image::open(&exr_path).unwrap().to_rgba32f();
        near(
            decoded.get_pixel(0, 0).0,
            [0.70976494, 0.11306122, 0.01405216, a],
            0.00003,
        );
        near(
            decoded.get_pixel(1, 0).0,
            [1.2249402, -0.04205696, -0.01963755, 1.],
            0.00003,
        );
        let png =
            crate::export::gpu_image_bytes(&frame, crate::export::ImageFormat::Png16, None, &stop)
                .unwrap();
        let out = root.join("managed.png");
        std::fs::write(&out, png).unwrap();
        assert!(detect(&out).unwrap().transform.is_some());
        let decoded = image::open(&out).unwrap().to_rgba16();
        near(
            decoded.get_pixel(0, 0).0.map(|v| f32::from(v) / 65535.),
            [0.85957, 0.3704, 0.12343, a],
            0.00004,
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
