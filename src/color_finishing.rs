//! Explicit preview soft proof and final output interpretation. The native
//! working space remains linear sRGB. Neither choice changes scene lighting,
//! source interpretation, material numeric data, or monitor ICC state.
use crate::{document::Document, error, export::ImageFormat, gpu_output::TransferEncoding, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const TONE_FEATURE:&str="sdr-tone-mapping.v1";
pub const GAMUT_FEATURE:&str="sdr-gamut-compression.v1";
pub const HDR_OUTPUT_FEATURE:&str="hdr-movie-delivery.v1";
/// Composition-owned SDR presentation transform; integer hundredths of a
/// stop make saved settings stable and exactly comparable. EXR, numeric
/// images, source interpretation, lighting and compositing never use it.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct ToneMapping {
    pub exposure_hundredths:i16,
    pub filmic:bool,
    #[serde(default,skip_serializing_if="is_false")]
    pub gamut_compression:bool,
}
fn is_false(v:&bool)->bool{!*v}
impl ToneMapping {
    pub fn is_default(&self)->bool{*self==Self::default()}
    pub fn valid(self)->bool{(-1000..=1000).contains(&self.exposure_hundredths)}
    pub fn from_ev(exposure_ev:f64,filmic:bool)->Result<Self>{
        if !(-10. ..=10.).contains(&exposure_ev){return Err(error("INVALID_TONE_MAPPING","exposureEv","Exposure EV must be finite in -10..10"))}
        Ok(Self{exposure_hundredths:(exposure_ev*100.).round() as i16,filmic,gamut_compression:false})
    }
    pub fn exposure_ev(self)->f64{f64::from(self.exposure_hundredths)/100.}
    pub fn uniform(self)->[f32;4]{
        [(self.exposure_ev() as f32).exp2(),if self.filmic{1.}else{0.},if self.is_default(){0.}else{1.},if self.gamut_compression{1.}else{0.}]
    }
    // Explicit CPU reference encoder oracle; production uses shared WGSL.
    pub(crate) fn reference(self,rgb:[f32;3])->[f32;3]{
        if self.is_default(){return rgb;}
        let gain=self.uniform()[0];
        let max=rgb.into_iter().fold(0.,f32::max);
        let exposed=max*gain;
        if self.filmic && exposed>0.6 {
            let shoulder=1.-0.16/(exposed-0.2);
            return rgb.map(|v|(v/max)*shoulder);
        }
        rgb.map(|v|v*gain)
    }
}
pub fn display_tone(doc:&Document)->ToneMapping{
    if crate::scene_render_settings::layout_requested(doc){ToneMapping::default()}
    else{doc.composition().render_engine.tone_mapping}
}
pub const FEATURE: &str = "color-finishing.v1";
pub const EXT: &str = "org.aetherflow.color-finishing";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProofView {
    #[default]
    Legacy,
    Srgb,
    DisplayP3,
    Rec709Gamma24,
}
impl ProofView {
    pub const ALL: [Self; 4] = [
        Self::Legacy,
        Self::Srgb,
        Self::DisplayP3,
        Self::Rec709Gamma24,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Legacy => "Legacy SDR view",
            Self::Srgb => "sRGB soft proof",
            Self::DisplayP3 => "Display P3 gamut soft proof",
            Self::Rec709Gamma24 => "Rec.709 signal / gamma 2.4 proof",
        }
    }
    pub(crate) fn code(self) -> u32 {
        match self {
            Self::Legacy => 0,
            Self::Srgb => 1,
            Self::DisplayP3 => 2,
            Self::Rec709Gamma24 => 3,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputProfile {
    #[default]
    Legacy,
    Srgb,
    DisplayP3,
    Rec709,
    Linear709,
    LinearP3,
    Linear2020,
    Rec2020Pq,
    Rec2020Hlg,
}
impl OutputProfile {
    pub const ALL: [Self; 7] = [
        Self::Legacy,
        Self::Srgb,
        Self::DisplayP3,
        Self::Rec709,
        Self::Linear709,
        Self::LinearP3,
        Self::Linear2020,
    ];
    // Movie-only HDR profiles are listed in Render Queue, not as still
    // defaults. Keeping the original ALL list preserves existing choices.
    pub const DELIVERY:[Self;9]=[Self::Legacy,Self::Srgb,Self::DisplayP3,Self::Rec709,Self::Linear709,Self::LinearP3,Self::Linear2020,Self::Rec2020Pq,Self::Rec2020Hlg];
    pub fn hdr(self)->bool{matches!(self,Self::Rec2020Pq|Self::Rec2020Hlg)}
    pub fn hdr_delivery(self)->Option<HdrDelivery>{match self{Self::Rec2020Pq=>Some(HdrDelivery{transfer:"pq",reference_white_nits:203,signal_peak_nits:10000,hlg_system_gamma:None}),Self::Rec2020Hlg=>Some(HdrDelivery{transfer:"hlg",reference_white_nits:203,signal_peak_nits:1000,hlg_system_gamma:Some(1.2)}),_=>None}}
    pub fn id(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Srgb => "srgb",
            Self::DisplayP3 => "display-p3",
            Self::Rec709 => "rec709",
            Self::Linear709 => "linear709",
            Self::LinearP3 => "linear-p3",
            Self::Linear2020 => "linear2020",
            Self::Rec2020Pq => "rec2020-pq",
            Self::Rec2020Hlg => "rec2020-hlg",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Legacy => "Legacy (format default)",
            Self::Srgb => "sRGB IEC 61966-2-1",
            Self::DisplayP3 => "Display P3",
            Self::Rec709 => "Rec.709 (camera transfer)",
            Self::Linear709 => "Linear sRGB / Rec.709",
            Self::LinearP3 => "Linear Display P3",
            Self::Linear2020 => "Linear Rec.2020",
            Self::Rec2020Pq => "Rec.2020 PQ HDR · 203 nit reference",
            Self::Rec2020Hlg => "Rec.2020 HLG HDR · 1000 nit assumption",
        }
    }
    pub fn supports_image(self, format: ImageFormat) -> bool {
        self == Self::Legacy
            || if format == ImageFormat::Exr32 {
                matches!(self, Self::Linear709 | Self::LinearP3 | Self::Linear2020)
            } else {
                matches!(self, Self::Srgb | Self::DisplayP3 | Self::Rec709)
            }
    }
    pub fn supports_movie(self) -> bool {
        matches!(self, Self::Legacy | Self::Srgb | Self::Rec709)
    }
    /// P3 SDR is admitted only on the explicit high-precision ProRes route.
    /// The legacy movie admission contract remains unchanged.
    pub fn supports_movie_codec(self,codec:crate::movie::Codec)->bool{
        if let Some(target)=codec.hdr_profile(){self==target}else{self.supports_movie()||(self==Self::DisplayP3&&codec.high_bit())}
    }
    pub fn validate_movie_codec(self,codec:crate::movie::Codec)->Result<()>{
        if self.supports_movie_codec(codec){Ok(())}
        else{Err(error("UNSUPPORTED_OUTPUT_PROFILE","movie","Select matching Main10 PQ/HLG codec for HDR, High Precision ProRes for Display P3 SDR, or SDR sRGB/Rec.709. Linear profiles are EXR only."))}
    }
    pub fn validate_image(self, format: ImageFormat) -> Result<()> {
        if self.supports_image(format) {
            Ok(())
        } else {
            Err(error(
                "UNSUPPORTED_OUTPUT_PROFILE",
                "export",
                &format!("{} cannot be encoded by {}", self.label(), format.label()),
            ))
        }
    }
    pub fn validate_movie(self) -> Result<()> {
        if self.supports_movie() {
            Ok(())
        } else {
            Err(error(
                "UNSUPPORTED_OUTPUT_PROFILE",
                "movie",
                "Native movie supports SDR sRGB or BT.709 transfer, not P3, linear, PQ or HLG",
            ))
        }
    }
    pub(crate) fn transfer(self, format: ImageFormat) -> TransferEncoding {
        match self {
            Self::Legacy => {
                if format == ImageFormat::Exr32 {
                    TransferEncoding::Linear
                } else {
                    TransferEncoding::Srgb
                }
            }
            Self::Srgb => TransferEncoding::Srgb,
            Self::DisplayP3 => TransferEncoding::DisplayP3,
            Self::Rec709 => TransferEncoding::Rec709,
            Self::Linear709 => TransferEncoding::Linear,
            Self::LinearP3 => TransferEncoding::LinearP3,
            Self::Linear2020 => TransferEncoding::Linear2020,
            // HDR profiles are movie-only, validated before still packing.
            Self::Rec2020Pq|Self::Rec2020Hlg=>TransferEncoding::Linear2020,
        }
    }
}
/// Explicit HDR signal assumptions, not mastering display metadata. PQ
/// reference white is 203 cd/m², absolute signal ceiling 10000 cd/m².
/// HLG is the inverse of our existing 1000-nit, gamma 1.2 input model.
#[derive(Clone,Copy,Debug,PartialEq,Serialize)]
#[serde(rename_all="camelCase")]
pub struct HdrDelivery{
    pub transfer:&'static str,
    pub reference_white_nits:u16,
    pub signal_peak_nits:u16,
    #[serde(skip_serializing_if="Option::is_none")]
    pub hlg_system_gamma:Option<f32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    version: u32,
    #[serde(default)]
    output: OutputProfile,
    #[serde(default)]
    proof: BTreeMap<String, ProofView>,
}
fn read(doc: &Document) -> Result<Settings> {
    match doc.extensions.get(EXT) {
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| error("INVALID_COLOR_FINISHING", EXT, &e.to_string())),
        None => Ok(Settings {
            version: 1,
            output: OutputProfile::Legacy,
            proof: BTreeMap::new(),
        }),
    }
}
pub fn validate(doc: &Document) -> Result<()> {
    let s = read(doc)?;
    if s.version != 1
        || (s.output.hdr()&&!doc.required_features.iter().any(|f|f==HDR_OUTPUT_FEATURE))
        || s.proof.len() > 10000
        || ((s.output != OutputProfile::Legacy || !s.proof.is_empty())
            && !doc.required_features.iter().any(|f| f == FEATURE))
        || s.proof
            .iter()
            .any(|(id, v)| id.is_empty() || id.len() > 256 || *v == ProofView::Legacy)
    {
        return Err(error(
            "INVALID_COLOR_FINISHING",
            EXT,
            "Invalid preview/output settings or feature",
        ));
    }
    Ok(())
}
pub fn output(doc: &Document) -> OutputProfile {
    doc.extensions
        .get(EXT)
        .and_then(|v| v.get("output"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
pub fn proof(doc: &Document, id: &str) -> ProofView {
    doc.extensions
        .get(EXT)
        .and_then(|v| v.get("proof"))
        .and_then(|v| v.get(id))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
fn store(doc: &mut Document, s: Settings) {
    if s.output.hdr(){crate::editor::feature(doc,HDR_OUTPUT_FEATURE);}else{doc.required_features.retain(|f|f!=HDR_OUTPUT_FEATURE);}
    if s.output == OutputProfile::Legacy && s.proof.is_empty() {
        doc.extensions.remove(EXT);
        doc.required_features.retain(|f| f != FEATURE);
    } else {
        doc.extensions.insert(
            EXT.into(),
            serde_json::to_value(s).expect("typed color finishing settings"),
        );
        crate::editor::feature(doc, FEATURE);
    }
}
pub fn set_output(doc: &mut Document, p: OutputProfile) -> Result<()> {
    let mut s = read(doc)?;
    s.output = p;
    store(doc, s);
    Ok(())
}
pub fn set_proof(doc: &mut Document, id: &str, p: ProofView) -> Result<()> {
    if !doc.compositions.iter().any(|c| c.id == id) {
        return Err(error("MISSING_OBJECT", id, "Composition missing"));
    }
    let mut s = read(doc)?;
    if p == ProofView::Legacy {
        s.proof.remove(id);
    } else {
        s.proof.insert(id.to_owned(), p);
    }
    store(doc, s);
    Ok(())
}

// D65 primaries, published linear RGB/XYZ conversion matrices. Signed float
// output is preserved for EXR. SDR clipping occurs only at output quantization.
const TO_P3: [[f32; 3]; 3] = [
    [0.8224619687, 0.1775380313, 0.],
    [0.03319419885, 0.9668058011, 0.],
    [0.01708263072, 0.07239744066, 0.9105199286],
];
const TO_2020: [[f32; 3]; 3] = [
    [0.6274038959, 0.3292830384, 0.0433130657],
    [0.0690972894, 0.9195403951, 0.0113623156],
    [0.0163914389, 0.0880133079, 0.8955952532],
];
fn matrix(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (0..3).map(|j| m[i][j] * v[j]).sum())
}
pub(crate) fn reference_encode(profile: OutputProfile, rgb: [f32; 3]) -> [f32; 3] {
    reference_encode_gamut(profile,rgb,false)
}
fn reference_gamut_fit(rgb:[f32;3],weights:[f32;3])->[f32;3]{
    if rgb.into_iter().all(|v|(0. ..=1.).contains(&v)){return rgb;}
    let y=rgb.into_iter().zip(weights).map(|(x,k)|x*k).sum::<f32>();
    if y<=0.{return [0.;3];}if y>=1.{return [1.;3];}
    let chroma=rgb.map(|x|x-y);let mut scale=1f32;
    for d in chroma {if d>0.{scale=scale.min((1.-y)/d);}else if d<0.{scale=scale.min(-y/d);}}
    chroma.map(|d|(y+d*scale).clamp(0.,1.))
}
pub(crate) fn reference_encode_gamut(profile: OutputProfile, rgb: [f32; 3],gamut:bool) -> [f32; 3] {
    let mut linear = match profile {
        OutputProfile::DisplayP3 | OutputProfile::LinearP3 => matrix(TO_P3, rgb),
        OutputProfile::Linear2020 => matrix(TO_2020, rgb),
        _ => rgb,
    };
    if gamut{match profile {
        OutputProfile::DisplayP3=>linear=reference_gamut_fit(linear,[0.22897456,0.69173852,0.07928691]),
        OutputProfile::Srgb|OutputProfile::Rec709=>linear=reference_gamut_fit(linear,[0.212639,0.71516868,0.07219232]),
        _=>{}
    }}
    match profile {
        OutputProfile::Srgb | OutputProfile::DisplayP3 => linear.map(|v| {
            if v <= 0.0031308 {
                v * 12.92
            } else {
                1.055 * v.powf(1. / 2.4) - 0.055
            }
        }),
        OutputProfile::Rec709 => linear.map(|v| {
            if v < 0.018 {
                4.5 * v
            } else {
                1.099 * v.powf(0.45) - 0.099
            }
        }),
        _ => linear,
    }
}
const RGB709: [[f64; 3]; 3] = [
    [0.4123907993, 0.3575843394, 0.1804807884],
    [0.2126390059, 0.7151686788, 0.0721923154],
    [0.0193308187, 0.1191947798, 0.9505321522],
];
const P3XYZ: [[f64; 3]; 3] = [
    [0.4865709486, 0.2656676932, 0.1982172852],
    [0.2289745641, 0.6917385218, 0.0792869141],
    [0., 0.0451133819, 1.0439443689],
];
const D65_D50: [[f64; 3]; 3] = [
    [1.0479297925, 0.0229468706, -0.0501922663],
    [0.0296278088, 0.9904344268, -0.0170737991],
    [-0.0092430406, 0.0150551915, 0.7518742814],
];
fn fixed(v: f64) -> [u8; 4] {
    ((v * 65536.).round() as i32).to_be_bytes()
}
fn xyz_tag(v: [f64; 3]) -> Vec<u8> {
    let mut b = b"XYZ ".to_vec();
    b.extend([0; 4]);
    for x in v {
        b.extend(fixed(x));
    }
    b
}
fn mluc_tag(text: &str) -> Vec<u8> {
    let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let mut b = b"mluc".to_vec();
    b.extend([0; 4]);
    b.extend(1u32.to_be_bytes());
    b.extend(12u32.to_be_bytes());
    b.extend(b"enUS");
    b.extend((utf16.len() as u32).to_be_bytes());
    b.extend(28u32.to_be_bytes());
    b.extend(utf16);
    b
}
/// Generated, deterministic ICC v4 matrix/TRC output profiles. No bundled
/// proprietary ICC files. Values are actual D50-adapted colorants and inverse
/// output transfer. The profile describes the RGB values written to PNG.
pub fn output_icc(p: OutputProfile) -> Option<Vec<u8>> {
    let (mat, curve, name) = match p {
        OutputProfile::Srgb => (
            RGB709,
            [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045],
            "AetherFlow sRGB",
        ),
        OutputProfile::DisplayP3 => (
            P3XYZ,
            [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045],
            "AetherFlow Display P3",
        ),
        OutputProfile::Rec709 => (
            RGB709,
            [1. / 0.45, 1. / 1.099, 0.099 / 1.099, 1. / 4.5, 0.081],
            "AetherFlow Rec.709 camera transfer",
        ),
        _ => return None,
    };
    let adapted: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| D65_D50[i][k] * mat[k][j]).sum())
    });
    let mut trc = b"para".to_vec();
    trc.extend([0; 4]);
    trc.extend(3u16.to_be_bytes());
    trc.extend([0; 2]);
    for x in curve {
        trc.extend(fixed(x));
    }
    let mut chad = b"sf32".to_vec();
    chad.extend([0; 4]);
    for x in D65_D50.iter().flatten() {
        chad.extend(fixed(*x));
    }
    let mut tags = vec![
        (*b"desc", mluc_tag(name)),
        (*b"cprt", mluc_tag("Generated by AetherFlow")),
        (*b"wtpt", xyz_tag([0.9642, 1., 0.8249])),
        (*b"chad", chad),
    ];
    for (i, key) in [*b"rXYZ", *b"gXYZ", *b"bXYZ"].into_iter().enumerate() {
        tags.push((key, xyz_tag([adapted[0][i], adapted[1][i], adapted[2][i]])));
    }
    for key in [*b"rTRC", *b"gTRC", *b"bTRC"] {
        tags.push((key, trc.clone()));
    }
    let mut out = vec![0; 132 + tags.len() * 12];
    out[4..8].copy_from_slice(b"aflw");
    out[8..12].copy_from_slice(&[4, 0x30, 0, 0]);
    out[12..16].copy_from_slice(b"mntr");
    out[16..20].copy_from_slice(b"RGB ");
    out[20..24].copy_from_slice(b"XYZ ");
    for (i, v) in [2026u16, 1, 1, 0, 0, 0].into_iter().enumerate() {
        out[24 + i * 2..26 + i * 2].copy_from_slice(&v.to_be_bytes());
    }
    out[36..40].copy_from_slice(b"acsp");
    out[64..68].copy_from_slice(&1u32.to_be_bytes());
    out[68..72].copy_from_slice(&fixed(0.9642));
    out[72..76].copy_from_slice(&fixed(1.));
    out[76..80].copy_from_slice(&fixed(0.8249));
    out[80..84].copy_from_slice(b"aflw");
    out[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    for (i, (tag, value)) in tags.into_iter().enumerate() {
        let p = 132 + i * 12;
        let o = out.len();
        out[p..p + 4].copy_from_slice(&tag);
        out[p + 4..p + 8].copy_from_slice(&(o as u32).to_be_bytes());
        out[p + 8..p + 12].copy_from_slice(&(value.len() as u32).to_be_bytes());
        out.extend(value);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let len = out.len() as u32;
    out[..4].copy_from_slice(&len.to_be_bytes());
    Some(out)
}
pub fn exr_chromaticities(p: OutputProfile) -> Option<exr::meta::attribute::Chromaticities> {
    use exr::{math::Vec2, meta::attribute::Chromaticities};
    let [r, g, b] = match p {
        OutputProfile::Linear709 => [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]],
        OutputProfile::LinearP3 => [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]],
        OutputProfile::Linear2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]],
        _ => return None,
    };
    Some(Chromaticities {
        red: Vec2(r[0], r[1]),
        green: Vec2(g[0], g[1]),
        blue: Vec2(b[0], b[1]),
        white: Vec2(0.3127, 0.3290),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Time, editor, export, gpu_frame::GpuFrame, render};
    use std::sync::atomic::AtomicBool;
    fn sample_near(a: [f32; 3], b: [f32; 3], eps: f32) {
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < eps, "{a:?} != {b:?}");
        }
    }
    const RGB: [f32; 3] = [0.60382734, 0.13286832, 0.03310477];
    #[test]
    fn proof_and_output_are_independent_undo_and_formats_refuse() {
        use crate::session::{Command, Session};
        let old = editor::blank();
        let id = old.composition().id.clone();
        let mut doc = old.clone();
        set_proof(&mut doc, &id, ProofView::Rec709Gamma24).unwrap();
        assert_eq!(output(&doc), OutputProfile::Legacy);
        set_output(&mut doc, OutputProfile::DisplayP3).unwrap();
        assert_eq!(proof(&doc, &id), ProofView::Rec709Gamma24);
        doc.validate().unwrap();
        assert_eq!(Document::parse(&doc.serialize().unwrap()).unwrap(), doc);
        let mut session = Session::new(old.clone()).unwrap();
        session
            .apply(
                0,
                &[Command::ReplaceDocument {
                    document: doc.clone(),
                }],
            )
            .unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, old);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, doc);
        assert!(OutputProfile::DisplayP3.validate_movie().is_err());
        assert!(OutputProfile::Linear2020
            .validate_image(ImageFormat::Png16)
            .is_err());
        assert!(OutputProfile::Srgb
            .validate_image(ImageFormat::Exr32)
            .is_err());
        set_output(&mut doc, OutputProfile::Legacy).unwrap();
        set_proof(&mut doc, &id, ProofView::Legacy).unwrap();
        assert_eq!(doc, old);
    }
    #[test]
    fn independent_rgb_values_and_generated_profiles_match_inverse() {
        sample_near(
            reference_encode(OutputProfile::DisplayP3, RGB),
            [0.74851695, 0.42158484, 0.24799432],
            0.000003,
        );
        sample_near(
            reference_encode(OutputProfile::Rec709, RGB),
            [0.77680706, 0.34413632, 0.13810921],
            0.000003,
        );
        sample_near(
            reference_encode(OutputProfile::Linear2020, RGB),
            [0.42402878, 0.16427677, 0.05124025],
            0.000003,
        );
        for p in [OutputProfile::DisplayP3, OutputProfile::Rec709] {
            let profile = output_icc(p).unwrap();
            let inverse = crate::source_color::parse_matrix_icc(&profile)
                .expect("generated output ICC supported by source parser");
            sample_near(inverse.oracle(reference_encode(p, RGB)), RGB, 0.00007);
        }
    }
    #[test]
    #[ignore = "explicit native GPU TIFF writer and reimport qualification"]
    fn native_tiff_color_profile_alpha_provenance_and_sequence() {
        let root=std::env::temp_dir().join(format!("afs-tiff-out-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let stop=AtomicBool::new(false);
        let img=render::Image{role:render::ImageRole::Color,width:3,height:1,time:Time::new(0,1).unwrap(),
            pixels:vec![[RGB[0]*0.5,RGB[1]*0.5,RGB[2]*0.5,0.5],[1.,0.,0.,1.],[0.;4]]};
        let f=GpuFrame::upload_image(&img,32,true).unwrap();
        let source_path=root.join("TIFF color source.afp");let mut saved=editor::blank();
        saved.composition_mut().name="Color & TIFF".into();
        crate::storage::SaveTarget::new(source_path.clone()).unwrap().save(&saved,crate::storage::Fault::None).unwrap();
        crate::provenance::attach(&mut saved,&source_path,true);crate::provenance::update_range(&mut saved,0,0);
        let origin=crate::provenance::get(&saved).unwrap();assert!(origin.details.is_some());
        for (p,expected) in [(OutputProfile::Srgb,[52428,26214,13107]),(OutputProfile::DisplayP3,[49054,27629,16252]),(OutputProfile::Rec709,[50908,22553,9051])]{
            for format in [ImageFormat::Tiff8,ImageFormat::Tiff16]{
                let bytes=export::gpu_image_bytes_profile(&f,format,p,Some(&origin),&stop).unwrap();
                let file=root.join(format!("{}-{}.tiff",p.id(),format.id()));std::fs::write(&file,&bytes).unwrap();
                let decoded=image::load_from_memory(&bytes).unwrap().to_rgba16();
                let value=decoded.get_pixel(0,0).0;let tol=if format==ImageFormat::Tiff8{130}else{1};
                for (i,target) in expected.into_iter().chain([32768]).enumerate(){assert!((i32::from(value[i])-target).abs()<=tol,"{format:?} {p:?} {value:?}");}
                assert_eq!(decoded.get_pixel(2,0).0,[0;4]);
                let mut tiff=tiff::decoder::Decoder::new(std::io::Cursor::new(&bytes)).unwrap();
                assert_eq!(tiff.get_tag_u16_vec(tiff::tags::Tag::ExtraSamples).unwrap(),vec![2]);
                assert_eq!(tiff.get_tag_u8_vec(tiff::tags::Tag::IccProfile).unwrap(),output_icc(p).unwrap());
                assert_eq!(tiff.get_tag_u8_vec(tiff::tags::Tag::Unknown(700)).unwrap(),origin.xml().unwrap().unwrap().as_bytes());
                let found=crate::provenance::from_render(&file).unwrap();assert_eq!(found,origin);
                let (opened,target)=crate::provenance::open_verified_project(&found,&source_path,false).unwrap();
                assert!(target.verify_saved().is_ok());assert_eq!(opened.composition().id,found.composition);
                let detected=crate::source_color::detect(&file).unwrap().transform.unwrap();
                sample_near(detected.oracle([value[0] as f32/65535.,value[1] as f32/65535.,value[2] as f32/65535.]),RGB,if format==ImageFormat::Tiff8{0.005}else{0.0001});
                let private=export::gpu_image_bytes_profile(&f,format,p,None,&stop).unwrap();
                let private_path=root.join("no-link.tiff");std::fs::write(&private_path,private).unwrap();
                assert!(crate::provenance::from_render(&private_path).is_err());
            }
        }
        let mut doc=editor::blank();let c=doc.composition_mut();c.width=4;c.height=2;
        let l=&mut c.layers[0];l.position=[0.,0.];l.size=[4.,2.];l.color_linear=[RGB[0] as f64,RGB[1] as f64,RGB[2] as f64,1.];l.opacity=0.5;l.effects.clear();l.tracks.clear();
        crate::precision::set(&mut doc,32).unwrap();set_output(&mut doc,OutputProfile::DisplayP3).unwrap();export::set_image_format(&mut doc,ImageFormat::Tiff16);
        let seq_source=root.join("Sequence source.afp");crate::storage::SaveTarget::new(seq_source.clone()).unwrap().save(&doc,crate::storage::Fault::None).unwrap();
        crate::provenance::attach(&mut doc,&seq_source,true);
        let seq=root.join("sequence");let report=export::sequence_gpu(&doc,0,&seq,0,1,&stop,|_|{}).unwrap();
        assert_eq!(report.output_color_profile,Some("display-p3"));assert_eq!(report.format,"aetherflow.tiff-sequence.v1");assert_eq!(report.completed_frames,2);
        for n in [0,1] {
            let found=crate::provenance::from_render(&seq.join(format!("frame-{n:06}.tiff"))).unwrap();
            let details=found.details.as_ref().unwrap();assert_eq!((details.first_frame,details.last_frame),(Some(0),Some(1)));
            let (opened,_)=crate::provenance::open_verified_project(&found,&seq_source,false).unwrap();assert_eq!(opened.composition().id,found.composition);
            assert_eq!(crate::provenance::Origin::from_xml(&std::fs::read_to_string(seq.join(crate::provenance::SEQUENCE_XMP)).unwrap()).unwrap(),found);
        }
        let value=image::open(seq.join("frame-000000.tiff")).unwrap().to_rgba16().get_pixel(0,0).0;
        for (i,target) in [49054i32,27629,16252,32768].into_iter().enumerate(){assert!((i32::from(value[i])-target).abs()<=1);}
        assert!(export::gpu_image_bytes_profile(&f,ImageFormat::Tiff16,OutputProfile::Linear2020,None,&stop).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "explicit real native GPU output profile qualification"]
    fn native_output_profiles_convert_pixels_tag_and_roundtrip() {
        let root = std::env::temp_dir().join(format!("afs-color-out-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let stop = AtomicBool::new(false);
        let img = render::Image {
            role: render::ImageRole::Color,
            width: 3,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![
                [RGB[0] * 0.5, RGB[1] * 0.5, RGB[2] * 0.5, 0.5],
                [1.2249402, -0.04205696, -0.01963755, 1.],
                [0.; 4],
            ],
        };
        let frame = GpuFrame::upload_image(&img, 32, true).unwrap();
        let origin = crate::provenance::Origin {
            format: "aetherflow.render-origin".into(),
            version: 1,
            project_path: "/tmp/color-source.afp".into(),
            composition: "color-comp".into(),
            details: None,
        };
        for (p, expected) in [
            (OutputProfile::Srgb, [52428, 26214, 13107]),
            (OutputProfile::DisplayP3, [49054, 27629, 16252]),
            (OutputProfile::Rec709, [50908, 22553, 9051]),
        ] {
            for format in [ImageFormat::Png8, ImageFormat::Png16] {
                let bytes =
                    export::gpu_image_bytes_profile(&frame, format, p, Some(&origin), &stop)
                        .unwrap();
                let file = root.join(format!("{}-{}.png", p.id(), format.id()));
                std::fs::write(&file, &bytes).unwrap();
                let actual = image::load_from_memory(&bytes).unwrap().to_rgba16();
                let value = actual.get_pixel(0, 0).0;
                let tolerance = if format == ImageFormat::Png8 { 130 } else { 1 };
                for i in 0..3 {
                    assert!(
                        (i32::from(value[i]) - expected[i]).abs() <= tolerance,
                        "{p:?} {value:?} != {expected:?}"
                    );
                }
                assert!((i32::from(value[3]) - 32768).abs() <= tolerance);
                assert_eq!(actual.get_pixel(2, 0).0, [0; 4]);
                let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
                let reader = decoder.read_info().unwrap();
                if p == OutputProfile::Srgb {
                    assert!(reader.info().srgb.is_some());
                    assert!(reader.info().icc_profile.is_none());
                } else {
                    assert!(reader.info().srgb.is_none());
                    assert!(reader.info().icc_profile.is_some());
                }
                let t = crate::source_color::detect(&file)
                    .unwrap()
                    .transform
                    .unwrap();
                sample_near(
                    t.oracle([
                        value[0] as f32 / 65535.,
                        value[1] as f32 / 65535.,
                        value[2] as f32 / 65535.,
                    ]),
                    RGB,
                    if format == ImageFormat::Png8 {
                        0.005
                    } else {
                        0.0001
                    },
                );
                assert_eq!(crate::provenance::from_render(&file).unwrap(), origin);
            }
        }
        for (p, linear) in [
            (OutputProfile::Linear709, RGB),
            (OutputProfile::LinearP3, [0.5202142, 0.14850143, 0.05007684]),
            (
                OutputProfile::Linear2020,
                [0.42402878, 0.16427677, 0.05124025],
            ),
        ] {
            let bytes = export::gpu_image_bytes_profile(
                &frame,
                ImageFormat::Exr32,
                p,
                Some(&origin),
                &stop,
            )
            .unwrap();
            let file = root.join(format!("{}.exr", p.id()));
            std::fs::write(&file, bytes).unwrap();
            let meta = exr::meta::MetaData::read_from_file(&file, false).unwrap();
            assert_eq!(
                meta.headers[0].shared_attributes.chromaticities,
                exr_chromaticities(p)
            );
            let data = image::open(&file).unwrap().to_rgba32f();
            let a = data.get_pixel(0, 0).0;
            sample_near([a[0], a[1], a[2]], linear, 0.000003);
            assert_eq!(a[3], 0.5);
            let t = crate::source_color::detect(&file)
                .unwrap()
                .transform
                .unwrap();
            let red = data.get_pixel(1, 0).0;
            sample_near(
                t.oracle([red[0], red[1], red[2]]),
                [1.2249402, -0.04205696, -0.01963755],
                0.00002,
            );
            assert_eq!(data.get_pixel(2, 0).0, [0.; 4]);
            assert_eq!(crate::provenance::from_render(&file).unwrap(), origin);
        }
        assert!(export::gpu_image_bytes_profile(
            &frame,
            ImageFormat::Png16,
            OutputProfile::Linear2020,
            None,
            &stop
        )
        .is_err());
        for format in ImageFormat::ALL {
            assert_eq!(
                export::gpu_image_bytes(&frame, format, None, &stop).unwrap(),
                export::gpu_image_bytes_profile(&frame, format, OutputProfile::Legacy, None, &stop)
                    .unwrap()
            );
        }
        // Actual sequence callsite (not merely an output-packer test).
        let mut doc = editor::blank();
        let c = doc.composition_mut();
        c.width = 4;
        c.height = 2;
        let l = &mut c.layers[0];
        l.position = [0., 0.];
        l.size = [4., 2.];
        l.color_linear = [RGB[0] as f64, RGB[1] as f64, RGB[2] as f64, 1.];
        l.opacity = 0.5;
        l.effects.clear();
        l.tracks.clear();
        crate::precision::set(&mut doc, 32).unwrap();
        set_output(&mut doc, OutputProfile::DisplayP3).unwrap();
        export::set_image_format(&mut doc, ImageFormat::Png16);
        let seq = root.join("sequence");
        let report = export::sequence_gpu(&doc, 0, &seq, 0, 0, &stop, |_| {}).unwrap();
        assert_eq!(report.output_color_profile, Some("display-p3"));
        let value = image::open(seq.join("frame-000000.png"))
            .unwrap()
            .to_rgba16()
            .get_pixel(0, 0)
            .0;
        for (i, expected) in [49054i32, 27629, 16252, 32768].into_iter().enumerate() {
            assert!(
                (i32::from(value[i]) - expected).abs() <= 1,
                "sequence {value:?}"
            );
        }
        // Movie intermediates remain sRGB, irrespective of movie transfer.
        set_output(&mut doc, OutputProfile::Rec709).unwrap();
        let movie = root.join("movie-intermediate");
        let report =
            export::sequence_gpu_movie_intermediates(&doc, 0, &movie, 0, 0, &stop, |_| {}).unwrap();
        assert_eq!(report.output_color_profile, Some("srgb"));
        let value = image::open(movie.join("frame-000000.png"))
            .unwrap()
            .to_rgba8()
            .get_pixel(0, 0)
            .0;
        assert_eq!(value, [204, 102, 51, 128]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
