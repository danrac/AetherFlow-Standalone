// Linear-sRGB working components -> explicit target gamut. Output paths use
// straight RGB. Preview proof converts back to the SDR sRGB canvas; it does
// not treat the target's encoded components as monitor-native RGB.
fn working_to_p3(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(vec3<f32>(0.822461969,0.177538031,0.0),v),
        dot(vec3<f32>(0.033194199,0.966805801,0.0),v),
        dot(vec3<f32>(0.017082631,0.072397441,0.910519929),v));
}
fn p3_to_working(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(vec3<f32>(1.224940176,-0.224940176,0.0),v),
        dot(vec3<f32>(-0.042056955,1.042056955,0.0),v),
        dot(vec3<f32>(-0.019637554,-0.078636046,1.0982736),v));
}
fn working_to_2020(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(vec3<f32>(0.6274038959,0.3292830384,0.0433130657),v),
        dot(vec3<f32>(0.0690972894,0.9195403951,0.0113623156),v),
        dot(vec3<f32>(0.0163914389,0.0880133079,0.8955952532),v));
}
fn encode_rec709(v: f32) -> f32 {
    if v < 0.018 {return 4.5*v;}
    return 1.099*pow(v,0.45)-0.099;
}
fn soft_proof_rgb(rgb:vec3<f32>,proof:u32)->vec3<f32>{
    if proof==2u {
        return clamp(p3_to_working(clamp(working_to_p3(rgb),vec3<f32>(0.0),vec3<f32>(1.0))),vec3<f32>(0.0),vec3<f32>(1.0));
    }
    if proof==3u {
        let v=clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));
        let signal=vec3<f32>(encode_rec709(v.x),encode_rec709(v.y),encode_rec709(v.z));
        return pow(clamp(signal,vec3<f32>(0.0),vec3<f32>(1.0)),vec3<f32>(2.4));
    }
    return clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));
}

// Shared, opt-in SDR scene-linear transform for composition display and
// encoder packer. Max-channel filmic shoulder preserves hue ratios and
// leaves the low range unchanged; exposure is applied before the shoulder.
// Not a color-space conversion or HDR mastering transform.
fn sdr_tone_rgb(rgb:vec3<f32>,tone:vec4<f32>)->vec3<f32>{
    if tone.z==0.0 {return rgb;}
    let maximum=max(0.0,max(rgb.r,max(rgb.g,rgb.b)));
    let exposed=maximum*tone.x;
    if tone.y>0.5 && exposed>0.6 {
        // Rational shoulder: continuous value and first derivative at 0.6;
        // retains distinct high-radiance patches better than an exponential.
        let shoulder=1.0-0.16/(exposed-0.2);
        return (rgb/maximum)*shoulder;
    }
    return rgb*tone.x;
}


// Opt-in target-gamut compression along the linear luminance-neutral axis.
// In-gamut values are bit-for-bit unchanged. Preserve target luminance and
// chromatic direction when luminance itself is inside SDR's representable
// range. Above/below SDR luminance maps to white/black; exposure/filmic is a
// separate preceding control. Never used on raw EXR, HDR or numeric inputs.
fn gamut_fit_sdr(rgb:vec3<f32>,weights:vec3<f32>)->vec3<f32>{
    if all(rgb>=vec3<f32>(0.0)) && all(rgb<=vec3<f32>(1.0)){return rgb;}
    let y=dot(rgb,weights);
    if y<=0.0{return vec3<f32>(0.0);}
    if y>=1.0{return vec3<f32>(1.0);}
    let chroma=rgb-vec3<f32>(y);
    var scale=1.0;
    for(var i=0u;i<3u;i=i+1u){
        let d=chroma[i];
        if d>0.0{scale=min(scale,(1.0-y)/d);}
        else if d<0.0{scale=min(scale,-y/d);}
    }
    return clamp(vec3<f32>(y)+chroma*scale,vec3<f32>(0.0),vec3<f32>(1.0));
}
fn gamut_fit_709(rgb:vec3<f32>)->vec3<f32>{
    return gamut_fit_sdr(rgb,vec3<f32>(0.212639,0.71516868,0.07219232));
}
fn gamut_fit_p3(rgb:vec3<f32>)->vec3<f32>{
    return gamut_fit_sdr(rgb,vec3<f32>(0.22897456,0.69173852,0.07928691));
}
fn soft_proof_rgb_gamut(rgb:vec3<f32>,proof:u32)->vec3<f32>{
    if proof==2u {
        // Simulate the intended P3 gamut, then fit the result for the
        // current sRGB presentation canvas without pretending it is P3.
        return gamut_fit_709(p3_to_working(gamut_fit_p3(working_to_p3(rgb))));
    }
    if proof==3u{
        let v=gamut_fit_709(rgb);
        let signal=vec3<f32>(encode_rec709(v.x),encode_rec709(v.y),encode_rec709(v.z));
        return pow(clamp(signal,vec3<f32>(0.0),vec3<f32>(1.0)),vec3<f32>(2.4));
    }
    return gamut_fit_709(rgb);
}
