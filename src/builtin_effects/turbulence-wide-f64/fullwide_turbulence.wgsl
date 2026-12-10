// Software IEEE-754 binary64 primitives for WGSL implementations that only
// provide binary32. Each operation rounds to nearest, ties to even.
// `W64` stores raw IEEE bits as (low32, high32); no host float operations are
// used for per-pixel arithmetic.

struct WideParams {
    width: u32,
    height: u32,
    octave_count: u32,
    flags: u32,
    amount: f32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    values: array<vec4<u32>, 18>,
};

@group(0) @binding(0) var wide_source: texture_2d<f32>;
@group(0) @binding(1) var wide_output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> wide_params: WideParams;
@group(0) @binding(3) var<storage, read_write> wide_fault_status: array<atomic<u32>>;
struct W64 { lo:u32, hi:u32 };
struct NoiseResult { value: W64, fault: u32 };
struct RouteResult { value: W64, fault: u32 };
struct W128 { v:array<u32,4> };
struct Decoded { sign:u32, kind:u32, exponent:i32, sig:W64 };
struct FloorResult { lo:u32, hi:u32, frac_lo:u32, frac_hi:u32, accepted:u32 };

const W64_ZERO:W64=W64(0u,0u);
const W64_ONE:W64=W64(0u,0x3ff00000u);
const W64_QNAN:W64=W64(0u,0x7ff80000u);
const W64_HALF: W64 = W64(0u, 0x3fe00000u);
const W64_TWO: W64 = W64(0u, 0x40000000u);
const W64_THREE: W64 = W64(0u, 0x40080000u);
const W64_QUARTER: W64 = W64(0u, 0x3fd00000u);
const W64_EIGHTH: W64 = W64(0u, 0x3fc00000u);
const W64_UNIT_SIGNIFICAND: W64 = W64(0u, 0x00100000u);

fn w64_is_zero(a:W64)->bool{return (a.hi&0x7fffffffu)==0u&&a.lo==0u;}
fn w64_is_nan(a:W64)->bool{return (a.hi&0x7ff00000u)==0x7ff00000u&&(a.hi&0x000fffffu)!=0u||((a.hi&0x7ff00000u)==0x7ff00000u&&(a.hi&0x000fffffu)==0u&&a.lo!=0u);}
fn w64_is_inf(a:W64)->bool{return (a.hi&0x7fffffffu)==0x7ff00000u&&a.lo==0u;}
fn w64_is_finite(a:W64)->bool{return (a.hi&0x7ff00000u)!=0x7ff00000u;}
fn w64_sign(a:W64)->u32{return a.hi>>31u;}
fn w64_abs(a:W64)->W64{return W64(a.lo,a.hi&0x7fffffffu);}
fn w64_neg(a:W64)->W64{return W64(a.lo,a.hi^0x80000000u);}
fn u64_is_zero(a:W64)->bool{return a.lo==0u&&a.hi==0u;}
fn u64_cmp(a:W64,b:W64)->i32{if a.hi<b.hi{return -1;}if a.hi>b.hi{return 1;}if a.lo<b.lo{return -1;}if a.lo>b.lo{return 1;}return 0;}
fn u64_add(a:W64,b:W64)->W64{let lo=a.lo+b.lo;let carry=select(0u,1u,lo<a.lo);return W64(lo,a.hi+b.hi+carry);}
fn u64_sub(a:W64,b:W64)->W64{let borrow=select(0u,1u,a.lo<b.lo);return W64(a.lo-b.lo,a.hi-b.hi-borrow);}
fn u64_shl(a:W64,n:u32)->W64{if n==0u{return a;}if n<32u{return W64(a.lo<<n,(a.hi<<n)|(a.lo>>(32u-n)));}if n<64u{return W64(0u,a.lo<<(n-32u));}return W64(0u,0u);}
fn u64_shr(a:W64,n:u32)->W64{if n==0u{return a;}if n<32u{return W64((a.lo>>n)|(a.hi<<(32u-n)),a.hi>>n);}if n<64u{return W64(a.hi>>(n-32u),0u);}return W64(0u,0u);}
fn u64_any_low_bits(a:W64,n:u32)->bool{if n==0u{return false;}if n<32u{return (a.lo&((1u<<n)-1u))!=0u;}if n==32u{return a.lo!=0u;}if n<64u{return a.lo!=0u||(a.hi&((1u<<(n-32u))-1u))!=0u;}return !u64_is_zero(a);}
fn u64_shr_jam(a:W64,n:u32)->W64{if n==0u{return a;}var q=u64_shr(a,n);if u64_any_low_bits(a,n){q.lo=q.lo|1u;}return q;}
fn u64_shl1(a:W64)->W64{return W64(a.lo<<1u,(a.hi<<1u)|(a.lo>>31u));}
fn u64_negate(a:W64)->W64{let inv=W64(~a.lo,~a.hi);return u64_add(inv,W64(1u,0u));}
fn u64_bit(a:W64,n:u32)->u32{if n<32u{return (a.lo>>n)&1u;}if n<64u{return (a.hi>>(n-32u))&1u;}return 0u;}
fn u64_set_bit(a:W64,n:u32)->W64{if n<32u{return W64(a.lo|(1u<<n),a.hi);}if n<64u{return W64(a.lo,a.hi|(1u<<(n-32u)));}return a;}
fn u64_any_below(a:W64,n:u32)->bool{return u64_any_low_bits(a,n);}

fn w64_decode(a:W64)->Decoded{
 let sign=a.hi>>31u;let eb=(a.hi>>20u)&0x7ffu;let frac_hi=a.hi&0x000fffffu;
 if eb==0x7ffu{return Decoded(sign,select(2u,3u,(frac_hi!=0u||a.lo!=0u)),0,W64(a.lo,frac_hi));}
 if eb==0u{
  if frac_hi==0u&&a.lo==0u{return Decoded(sign,1u,-1022,W64(0u,0u));}
  var sig=W64(a.lo,frac_hi);var exponent=-1022;
  loop{if (sig.hi&0x00100000u)!=0u{break;}sig=u64_shl(sig,1u);exponent=exponent-1;}
  return Decoded(sign,0u,exponent,sig);
 }
 return Decoded(sign,0u,i32(eb)-1023,W64(a.lo,frac_hi|0x00100000u));
}
fn u128_from_u64(a:W64)->W128{return W128(array<u32,4>(a.lo,a.hi,0u,0u));}
fn u128_add(a:W128,b:W128)->W128{
 var out:array<u32,4>;var carry=0u;
 for(var i=0u;i<4u;i=i+1u){let s=a.v[i]+b.v[i];let c0=select(0u,1u,s<a.v[i]);let t=s+carry;let c1=select(0u,1u,t<s);out[i]=t;carry=c0|c1;}
 return W128(out);
}
fn u128_sub(a:W128,b:W128)->W128{
 var out:array<u32,4>;var borrow=0u;
 for(var i=0u;i<4u;i=i+1u){let d=a.v[i]-b.v[i];let b0=select(0u,1u,a.v[i]<b.v[i]);let t=d-borrow;let b1=select(0u,1u,d<borrow);out[i]=t;borrow=b0|b1;}
 return W128(out);
}
fn u128_shr_jam(a:W128,n:u32)->W128{
 if n==0u{return a;}
 var out = array<u32,4>(0u,0u,0u,0u);let words=n/32u;let bits=n%32u;var sticky=false;
 for(var i=0u;i<4u;i=i+1u){
  if i<words{sticky=sticky||a.v[i]!=0u;}
  let src=i+words;
  if src<4u{
   var value=a.v[src]>>bits;
   if bits!=0u&&src+1u<4u{value=value|(a.v[src+1u]<<(32u-bits));}
   out[i]=value;
  }
 }
 if bits!=0u&&words<4u{sticky=sticky||(a.v[words]&((1u<<bits)-1u))!=0u;}
 if sticky{out[0]=out[0]|1u;}return W128(out);
}
fn u128_top_bit(a:W128)->i32{
 if a.v[3]!=0u{return 127-i32(countLeadingZeros(a.v[3]));}
 if a.v[2]!=0u{return 95-i32(countLeadingZeros(a.v[2]));}
 if a.v[1]!=0u{return 63-i32(countLeadingZeros(a.v[1]));}
 if a.v[0]!=0u{return 31-i32(countLeadingZeros(a.v[0]));}return -1;
}
fn mul32(a:u32,b:u32)->W64{
 let a0=a&0xffffu;let a1=a>>16u;let b0=b&0xffffu;let b1=b>>16u;
 let p0=a0*b0;let p1=a1*b0;let p2=a0*b1;let p3=a1*b1;
 let middle=(p0>>16u)+(p1&0xffffu)+(p2&0xffffu);
 let lo=(p0&0xffffu)|(middle<<16u);let hi=p3+(p1>>16u)+(p2>>16u)+(middle>>16u);
 return W64(lo,hi);
}
fn u128_mul53(a:W64,b:W64)->W128{
 let p00=mul32(a.lo,b.lo);let p01=mul32(a.lo,b.hi);let p10=mul32(a.hi,b.lo);let p11=mul32(a.hi,b.hi);
 let l0=p00.lo;let s1=p00.hi+p01.lo;let c1=select(0u,1u,s1<p00.hi);let t1=s1+p10.lo;let c2=select(0u,1u,t1<s1);
 let s2=p01.hi+p10.hi;let c3=select(0u,1u,s2<p01.hi);let t2=s2+p11.lo;let c4=select(0u,1u,t2<s2);let u2=t2+c1+c2;let c5=select(0u,1u,u2<t2);
 return W128(array<u32,4>(l0,t1,u2,p11.hi+c3+c4+c5));
}
fn w64_round_pack(sign:u32,exponent_in:i32,extended_in:W64)->W64{
 var e=exponent_in;var x=extended_in;
 if u64_is_zero(x){return W64(0u,sign<<31u);}
 if (x.hi&0x01000000u)!=0u{x=u64_shr_jam(x,1u);e=e+1;}
 loop{if (x.hi&0x00800000u)!=0u{break;}x=u64_shl(x,1u);e=e-1;}
 if e < -1022{x=u64_shr_jam(x,u32(-1022-e));e=-1022;}
 let discarded=x.lo&7u;var sig=u64_shr(x,3u);
 if discarded>4u||(discarded==4u&&(sig.lo&1u)!=0u){sig=u64_add(sig,W64(1u,0u));}
 if (sig.hi&0x00200000u)!=0u{sig=u64_shr(sig,1u);e=e+1;}
 if e>1023{return W64(0u,(sign<<31u)|0x7ff00000u);}
 if e < -1022{return W64(0u,sign<<31u);}
 if e == -1022&&(sig.hi&0x00100000u)==0u{return W64(sig.lo,(sign<<31u)|(sig.hi&0x000fffffu));}
 let encoded_exp=u32(e+1023);
 return W64(sig.lo,(sign<<31u)|(encoded_exp<<20u)|(sig.hi&0x000fffffu));
}
fn w64_add(a:W64,b:W64)->W64{
 if w64_is_nan(a)||w64_is_nan(b){return W64_QNAN;}
 let da=w64_decode(a);let db=w64_decode(b);
 if da.kind==2u||db.kind==2u{if da.kind==2u&&db.kind==2u&&da.sign!=db.sign{return W64_QNAN;}if da.kind==2u{return a;}return b;}
 if w64_is_zero(a)&&w64_is_zero(b){return W64(0u,(da.sign&db.sign)<<31u);}
 if w64_is_zero(a){return b;}if w64_is_zero(b){return a;}
 var x=da;var y=db;if x.exponent<y.exponent{let tmp=x;x=y;y=tmp;}
 let ex=u64_shl(x.sig,3u);let ey=u64_shr_jam(u64_shl(y.sig,3u),u32(x.exponent-y.exponent));
 if x.sign==y.sign{return w64_round_pack(x.sign,x.exponent,u64_add(ex,ey));}
 let cmp=u64_cmp(ex,ey);if cmp==0{return W64_ZERO;}
 if cmp>0{return w64_round_pack(x.sign,x.exponent,u64_sub(ex,ey));}
 return w64_round_pack(y.sign,x.exponent,u64_sub(ey,ex));
}
fn w64_sub(a:W64,b:W64)->W64{return w64_add(a,w64_neg(b));}
fn w64_mul(a:W64,b:W64)->W64{
 if w64_is_nan(a)||w64_is_nan(b){return W64_QNAN;}
 let da=w64_decode(a);let db=w64_decode(b);let sign=da.sign^db.sign;
 if (da.kind==2u&&db.kind==1u)||(db.kind==2u&&da.kind==1u){return W64_QNAN;}
 if da.kind==2u||db.kind==2u{return W64(0u,(sign<<31u)|0x7ff00000u);}
 if da.kind==1u||db.kind==1u{return W64(0u,sign<<31u);}
 // Multiplying by an exact power of two changes only the exponent. The
 // normalized significand is one; round_pack retains overflow/underflow RNE.
 if u64_cmp(db.sig,W64_UNIT_SIGNIFICAND)==0{return w64_round_pack(sign,da.exponent+db.exponent,u64_shl(da.sig,3u));}
 if u64_cmp(da.sig,W64_UNIT_SIGNIFICAND)==0{return w64_round_pack(sign,da.exponent+db.exponent,u64_shl(db.sig,3u));}
 let product=u128_mul53(da.sig,db.sig);let top=u128_top_bit(product);let shift=u32(top-55);
 let cut=u128_shr_jam(product,shift);let ext=W64(cut.v[0],cut.v[1]);let adjust=select(0,1,top==105);
 return w64_round_pack(sign,da.exponent+db.exponent+adjust,ext);
}
fn w64_div(a:W64,b:W64)->W64{
 if w64_is_nan(a)||w64_is_nan(b){return W64_QNAN;}
 let da=w64_decode(a);let db=w64_decode(b);let sign=da.sign^db.sign;
 if (da.kind==2u&&db.kind==2u)||(da.kind==1u&&db.kind==1u){return W64_QNAN;}
 if da.kind==2u||db.kind==1u{return W64(0u,(sign<<31u)|0x7ff00000u);}
 if da.kind==1u||db.kind==2u{return W64(0u,sign<<31u);}
 // Dividing by an exact power of two changes only the exponent. The general
 // restoring-division path remains the fallback for all other significands.
 if u64_cmp(db.sig,W64_UNIT_SIGNIFICAND)==0{return w64_round_pack(sign,da.exponent-db.exponent,u64_shl(da.sig,3u));}
 var exponent=da.exponent-db.exponent;var remainder=da.sig;
 if u64_cmp(da.sig,db.sig)<0{remainder=u64_sub(u64_shl1(da.sig),db.sig);exponent=exponent-1;}else{remainder=u64_sub(da.sig,db.sig);}
 var quotient=W64(0u,0x00800000u);
 for(var i=0u;i<55u;i=i+1u){remainder=u64_shl1(remainder);if u64_cmp(remainder,db.sig)>=0{remainder=u64_sub(remainder,db.sig);quotient=u64_set_bit(quotient,54u-i);}}
 if !u64_is_zero(remainder){quotient.lo=quotient.lo|1u;}
 return w64_round_pack(sign,exponent,quotient);
}
fn w64_from_u64(magnitude:W64)->W64{
 if u64_is_zero(magnitude){return W64_ZERO;}
 var top:i32;if magnitude.hi!=0u{top=63-i32(countLeadingZeros(magnitude.hi));}else{top=31-i32(countLeadingZeros(magnitude.lo));}
 var extended:W64;if top<=55{extended=u64_shl(magnitude,u32(55-top));}else{extended=u64_shr_jam(magnitude,u32(top-55));}
 return w64_round_pack(0u,top,extended);
}
fn w64_from_i64(bits:W64)->W64{let sign=bits.hi>>31u;var mag=bits;if sign!=0u{mag=u64_negate(bits);}let value=w64_from_u64(mag);return W64(value.lo,(value.hi&0x7fffffffu)|(sign<<31u));}
fn w64_floor_to_i64(a:W64)->FloorResult{
 let d=w64_decode(a);if d.kind==2u||d.kind==3u{return FloorResult(0u,0u,0u,0u,0u);}
 if d.kind==1u{return FloorResult(0u,0u,0u,0u,1u);}
 if d.exponent<0{
  if d.sign==0u{return FloorResult(0u,0u,a.lo,a.hi&0x7fffffffu,1u);}
  let frac=w64_sub(W64_ONE,w64_abs(a));return FloorResult(0xffffffffu,0xffffffffu,frac.lo,frac.hi,1u);
 }
 if d.exponent>63{return FloorResult(0u,0u,0u,0u,0u);}
 var whole:W64;var absfrac=W64_ZERO;
 if d.exponent>=52{whole=u64_shl(d.sig,u32(d.exponent-52));}
 else {let shift=u32(52-d.exponent);whole=u64_shr(d.sig,shift);absfrac=w64_sub(w64_abs(a),w64_from_u64(whole));}
 var floor_mag=whole;var frac=absfrac;
 if d.sign!=0u&&!w64_is_zero(absfrac){floor_mag=u64_add(floor_mag,W64(1u,0u));frac=w64_sub(W64_ONE,absfrac);}
 if d.sign==0u{
  if floor_mag.hi>0x7fffffff||(floor_mag.hi==0x7fffffff&&floor_mag.lo>0xfffffffeu){return FloorResult(0u,0u,0u,0u,0u);}
  return FloorResult(floor_mag.lo,floor_mag.hi,frac.lo,frac.hi,1u);
 }
 if floor_mag.hi>0x80000000u||(floor_mag.hi==0x80000000u&&floor_mag.lo!=0u){return FloorResult(0u,0u,0u,0u,0u);}
 let signed=u64_negate(floor_mag);
 return FloorResult(signed.lo,signed.hi,frac.lo,frac.hi,1u);
}
fn u64_round_right(a:W64,n:u32)->W64{
 if n==0u{return a;}var q=u64_shr(a,n);let guard=u64_bit(a,n-1u)!=0u;let sticky=u64_any_below(a,n-1u);if guard&&(sticky||(q.lo&1u)!=0u){q=u64_add(q,W64(1u,0u));}return q;
}
fn w64_to_f32_bits(a:W64)->u32{
 let sign=w64_sign(a);let d=w64_decode(a);if d.kind==3u{return 0x7fc00000u;}if d.kind==2u{return (sign<<31u)|0x7f800000u;}if d.kind==1u{return sign<<31u;}
 if d.exponent>127{return (sign<<31u)|0x7f800000u;}
 if d.exponent>=-126{
  let rounded=u64_round_right(d.sig,29u);var sig=rounded.lo;var e=d.exponent;if sig>=0x01000000u{sig=sig>>1u;e=e+1;}if e>127{return (sign<<31u)|0x7f800000u;}return (sign<<31u)|(u32(e+127)<<23u)|(sig&0x007fffffu);
 }
 let shift=-d.exponent-97; if shift>128{return sign<<31u;}
 let q=u64_round_right(d.sig,u32(shift));if q.lo>=0x00800000u{return (sign<<31u)|0x00800000u;}return (sign<<31u)|q.lo;
}
fn u64_mul(a:W64,b:W64)->W64{let low=mul32(a.lo,b.lo);let hi=low.hi+a.hi*b.lo+a.lo*b.hi;return W64(low.lo,hi);}
fn u64_xor(a:W64,b:W64)->W64{return W64(a.lo^b.lo,a.hi^b.hi);}
fn u64_shr30(a:W64)->W64{return W64((a.lo>>30u)|(a.hi<<2u),a.hi>>30u);}
fn u64_shr27(a:W64)->W64{return W64((a.lo>>27u)|(a.hi<<5u),a.hi>>27u);}
fn u64_shr31(a:W64)->W64{return W64((a.lo>>31u)|(a.hi<<1u),a.hi>>31u);}
// Narrow hash conversion only: `value` is the 53-bit unsigned mantissa
// `hash >> 11`, and `scale` is exactly -53, yielding [0,1). This is not a
// general scaled-integer conversion and assumes the resulting exponent is normal.
fn w64_from_u64_scaled(value:W64,scale:i32)->W64{
 if u64_is_zero(value){return W64_ZERO;}
 var top:i32;if value.hi!=0u{top=63-i32(countLeadingZeros(value.hi));}else{top=31-i32(countLeadingZeros(value.lo));}
 var sig:W64;if top<=52{sig=u64_shl(value,u32(52-top));}else{sig=u64_shr_jam(value,u32(top-52));}
 let e=top+scale;let expbits=u32(e+1023);return W64(sig.lo,(expbits<<20u)|(sig.hi&0x000fffffu));
}
fn w64_hash_u64(x:W64,y:W64,seed:W64)->W64{
 let c1=W64(0x7f4a7c15u,0x9e3779b9u);let c2=W64(0x1ce4e5b9u,0xbf58476du);let c3=W64(0x133111ebu,0x94d049bbu);
 var n=u64_xor(u64_mul(x,c1),u64_mul(y,c2));n=u64_xor(n,seed);
 n=u64_mul(u64_xor(n,u64_shr30(n)),c2);
 n=u64_mul(u64_xor(n,u64_shr27(n)),c3);
 n=u64_xor(n,u64_shr31(n));
 return w64_from_u64_scaled(u64_shr(n,11u),-53);
}

// Native test probe ABI: input words are [a.lo,a.hi,b.lo,b.hi], then
// [operation,x_floor.lo,x_floor.hi,seed.lo], then [y.lo,y.hi,seed.hi,0].
// Output words expose result bits and coherent-floor status for an independent
// Rust f64 oracle. Production effects will use their own typed raw-u32 ABI.
const W64_ONE_POINT_875: W64 = W64(0u, 0x3ffe0000u);
const W64_INVALID_FLOOR: u32 = 1u;
const W64_NONFINITE: u32 = 2u;
const W64_INVALID_CONTROL: u32 = 4u;
const WIDE_TRANSFORM_IDENTITY: u32 = 1u;
const WIDE_DOMAIN_PRESENT: u32 = 2u;

fn wide_param64(index: u32) -> W64 {
    let words = wide_params.values[index];
    return W64(words.x, words.y);
}
fn wide_equal(a: W64, b: W64) -> bool { return a.lo == b.lo && a.hi == b.hi; }
fn wide_hash_noise(x: W64, y: W64, seed: W64) -> NoiseResult {
    let fx = w64_floor_to_i64(x);
    let fy = w64_floor_to_i64(y);
    if fx.accepted == 0u || fy.accepted == 0u {
        return NoiseResult(W64_ZERO, W64_INVALID_FLOOR);
    }
    let ix = W64(fx.lo, fx.hi);
    let iy = W64(fy.lo, fy.hi);
    // Acceptance proves both signed neighbor increments fit before wrapping add.
    let ix1 = u64_add(ix, W64(1u, 0u));
    let iy1 = u64_add(iy, W64(1u, 0u));
    let sx = w64_mul(w64_mul(W64(fx.frac_lo, fx.frac_hi), W64(fx.frac_lo, fx.frac_hi)),
                     w64_sub(W64_THREE, w64_mul(W64_TWO, W64(fx.frac_lo, fx.frac_hi))));
    let sy = w64_mul(w64_mul(W64(fy.frac_lo, fy.frac_hi), W64(fy.frac_lo, fy.frac_hi)),
                     w64_sub(W64_THREE, w64_mul(W64_TWO, W64(fy.frac_lo, fy.frac_hi))));
    let h00 = w64_hash_u64(ix, iy, seed);
    let h10 = w64_hash_u64(ix1, iy, seed);
    let h01 = w64_hash_u64(ix, iy1, seed);
    let h11 = w64_hash_u64(ix1, iy1, seed);
    let one_minus_sx = w64_sub(W64_ONE, sx);
    let top = w64_add(w64_mul(h00, one_minus_sx), w64_mul(h10, sx));
    let bottom = w64_add(w64_mul(h01, one_minus_sx), w64_mul(h11, sx));
    let value = w64_add(w64_mul(top, w64_sub(W64_ONE, sy)), w64_mul(bottom, sy));
    if !w64_is_finite(value) {
        return NoiseResult(W64_ZERO, W64_NONFINITE);
    }
    return NoiseResult(value, 0u);
}
fn wide_fractal(x: W64, y: W64, seed: W64) -> RouteResult {
    let n0 = wide_hash_noise(x, y, seed);
    if n0.fault != 0u { return RouteResult(W64_ZERO, n0.fault); }
    let x2 = w64_mul(x, W64_TWO);
    let y2 = w64_mul(y, W64_TWO);
    let n1 = wide_hash_noise(x2, y2, u64_add(seed, W64(1u, 0u)));
    if n1.fault != 0u { return RouteResult(W64_ZERO, n1.fault); }
    let sum1 = w64_add(n0.value, w64_mul(n1.value, W64_HALF));
    let x4 = w64_mul(x, W64(0u, 0x40100000u));
    let y4 = w64_mul(y, W64(0u, 0x40100000u));
    let n2 = wide_hash_noise(x4, y4, u64_add(seed, W64(2u, 0u)));
    if n2.fault != 0u { return RouteResult(W64_ZERO, n2.fault); }
    let sum2 = w64_add(sum1, w64_mul(n2.value, W64_QUARTER));
    let x8 = w64_mul(x, W64(0u, 0x40200000u));
    let y8 = w64_mul(y, W64(0u, 0x40200000u));
    let n3 = wide_hash_noise(x8, y8, u64_add(seed, W64(3u, 0u)));
    if n3.fault != 0u { return RouteResult(W64_ZERO, n3.fault); }
    let sum3 = w64_add(sum2, w64_mul(n3.value, W64_EIGHTH));
    let value = w64_div(sum3, W64_ONE_POINT_875);
    if !w64_is_finite(value) { return RouteResult(W64_ZERO, W64_NONFINITE); }
    return RouteResult(value, 0u);
}
fn wide_fbm(x: W64, y: W64, seed: W64) -> RouteResult {
    let octave_count = wide_params.octave_count;
    if octave_count == 0u || octave_count > 8u {
        return RouteResult(W64_ZERO, W64_INVALID_CONTROL);
    }
    let lacunarity = wide_param64(2u);
    let persistence = wide_param64(3u);
    if wide_equal(lacunarity, W64_TWO) && wide_equal(persistence, W64_HALF) && octave_count == 4u {
        return wide_fractal(x, y, seed);
    }
    var frequency = W64_ONE;
    var amplitude = W64_ONE;
    var total = W64_ZERO;
    var normalization = W64_ZERO;
    var octave = 0u;
    loop {
        if octave >= octave_count { break; }
        let sample = wide_hash_noise(w64_mul(x, frequency), w64_mul(y, frequency),
                                     u64_add(seed, W64(octave, 0u)));
        if sample.fault != 0u { return RouteResult(W64_ZERO, sample.fault); }
        total = w64_add(total, w64_mul(sample.value, amplitude));
        normalization = w64_add(normalization, amplitude);
        frequency = w64_mul(frequency, lacunarity);
        amplitude = w64_mul(amplitude, persistence);
        octave = octave + 1u;
    }
    let value = w64_div(total, normalization);
    if !w64_is_finite(value) { return RouteResult(W64_ZERO, W64_NONFINITE); }
    return RouteResult(value, 0u);
}
fn wide_pixel_noise(pixel_x: u32, pixel_y: u32) -> RouteResult {
    let target_x = w64_from_u64(W64(pixel_x, 0u));
    let target_y = w64_from_u64(W64(pixel_y, 0u));
    var x = target_x;
    var y = target_y;
    var width = w64_from_u64(W64(wide_params.width, 0u));
    var height = w64_from_u64(W64(wide_params.height, 0u));
    if (wide_params.flags & WIDE_DOMAIN_PRESENT) != 0u {
        let a = wide_param64(10u);
        let b = wide_param64(11u);
        let c = wide_param64(12u);
        let d = wide_param64(13u);
        let tx = wide_param64(14u);
        let ty = wide_param64(15u);
        width = wide_param64(16u);
        height = wide_param64(17u);
        if !w64_is_finite(a) || !w64_is_finite(b) || !w64_is_finite(c)
            || !w64_is_finite(d) || !w64_is_finite(tx) || !w64_is_finite(ty)
            || !w64_is_finite(width) || !w64_is_finite(height) {
            return RouteResult(W64_ZERO, W64_INVALID_CONTROL);
        }
        x = w64_add(w64_add(w64_mul(a, target_x), w64_mul(c, target_y)), tx);
        y = w64_add(w64_add(w64_mul(b, target_x), w64_mul(d, target_y)), ty);
    }
    let scale = wide_param64(0u);
    let phase = wide_param64(1u);
    let lacunarity = wide_param64(2u);
    let persistence = wide_param64(3u);
    let pattern_phase = wide_param64(9u);
    if !w64_is_finite(scale) || !w64_is_finite(phase) || !w64_is_finite(pattern_phase)
        || !w64_is_finite(lacunarity) || !w64_is_finite(persistence)
        || w64_sign(scale) != 0u || u64_cmp(scale, W64_ONE) < 0
        || u64_cmp(lacunarity, W64_ONE) < 0
        || u64_cmp(lacunarity, W64(0u, 0x40100000u)) > 0
        || (w64_sign(persistence) != 0u && !w64_is_zero(persistence))
        || u64_cmp(w64_abs(persistence), W64_ONE) > 0
        || wide_params.octave_count == 0u || wide_params.octave_count > 8u {
        return RouteResult(W64_ZERO, W64_INVALID_CONTROL);
    }
    if (bitcast<u32>(wide_params.amount) & 0x7f800000u) == 0x7f800000u
        || wide_params.amount < 0.0 || wide_params.amount > 1.0 {
        return RouteResult(W64_ZERO, W64_INVALID_CONTROL);
    }
    var nx: W64;
    var ny: W64;
    if (wide_params.flags & WIDE_TRANSFORM_IDENTITY) != 0u {
        // Preserve both identity CPU branches: pattern phase is added afterward.
        nx = w64_add(w64_div(x, scale), phase);
        ny = w64_div(y, scale);
    } else {
        let center_x = w64_mul(width, W64_HALF);
        let center_y = w64_mul(height, W64_HALF);
        let dx = w64_sub(x, center_x);
        let dy = w64_sub(y, center_y);
        let sin = wide_param64(7u);
        let cos = wide_param64(8u);
        let offset_x = wide_param64(5u);
        let offset_y = wide_param64(6u);
        if !w64_is_finite(sin) || !w64_is_finite(cos)
            || !w64_is_finite(offset_x) || !w64_is_finite(offset_y) {
            return RouteResult(W64_ZERO, W64_INVALID_CONTROL);
        }
        let first = w64_sub(w64_mul(dx, cos), w64_mul(dy, sin));
        let shifted_x = w64_add(w64_add(first, center_x), offset_x);
        let shifted_y = w64_add(w64_add(w64_add(w64_mul(dx, sin), w64_mul(dy, cos)), center_y), offset_y);
        nx = w64_add(w64_div(shifted_x, scale), phase);
        ny = w64_div(shifted_y, scale);
    }
    nx = w64_add(nx, pattern_phase);
    if !w64_is_finite(nx) || !w64_is_finite(ny) { return RouteResult(W64_ZERO, W64_NONFINITE); }
    let seed = wide_param64(4u);
    return wide_fbm(nx, ny, seed);
}
// Convert every finite binary32 value exactly to W64. The only rounding in
// these helpers occurs at the same explicit binary32 operation boundaries as
// the CPU reference expression. Binary32 products fit exactly in binary64;
// binary64 addition has enough guard/sticky precision to round binary32 sums.
fn w64_from_f32_bits(bits: u32) -> W64 {
    let sign = bits >> 31u;
    let exponent = (bits >> 23u) & 0xffu;
    let fraction = bits & 0x007fffffu;
    if exponent == 0xffu {
        return W64(fraction << 29u, (sign << 31u) | 0x7ff00000u | (fraction >> 3u));
    }
    if exponent == 0u {
        if fraction == 0u { return W64(0u, sign << 31u); }
        let top = 31u - countLeadingZeros(fraction);
        let significand = fraction << (23u - top);
        let unbiased = i32(top) - 149;
        let encoded = u32(unbiased + 1023);
        return W64((significand & 0x007fffffu) << 29u, (sign << 31u) | (encoded << 20u) | ((significand & 0x007fffffu) >> 3u));
    }
    let encoded = exponent + (1023u - 127u);
    return W64(fraction << 29u, (sign << 31u) | (encoded << 20u) | (fraction >> 3u));
}
fn w64_f32_round(a: W64) -> W64 {
    return w64_from_f32_bits(w64_to_f32_bits(a));
}
fn f32_blend_channel_bits(source: u32, generated: u32, alpha: W64, keep: W64, amount: W64) -> u32 {
    let source_term = w64_f32_round(w64_mul(w64_from_f32_bits(source), keep));
    let generated_times_alpha = w64_f32_round(w64_mul(w64_from_f32_bits(generated), alpha));
    let generated_term = w64_f32_round(w64_mul(generated_times_alpha, amount));
    return w64_to_f32_bits(w64_add(source_term, generated_term));
}

fn wide_generated_color(value: W64) -> vec3<f32> {
    let gray = bitcast<f32>(w64_to_f32_bits(value));
    return vec3<f32>(gray, gray, gray);
}
@compute @workgroup_size(8, 8, 1)
fn wide_turbulence_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= wide_params.width || gid.y >= wide_params.height { return; }
    let position = vec2<i32>(gid.xy);
    let source = textureLoad(wide_source, position, 0);
    if wide_params.width == 0u || wide_params.height == 0u
        || wide_params.width > 8192u || wide_params.height > 8192u {
        atomicOr(&wide_fault_status[0], W64_INVALID_CONTROL);
        textureStore(wide_output, position, source);
        return;
    }
    let route = wide_pixel_noise(gid.x, gid.y);
    if route.fault != 0u {
        atomicOr(&wide_fault_status[0], route.fault);
        // This is diagnostic containment only. The host MUST read and reject any
        // nonzero job-level status before making the output available downstream.
        textureStore(wide_output, position, source);
        return;
    }
    let generated = wide_generated_color(route.value);
    let amount_bits = bitcast<u32>(wide_params.amount);
    let amount_exact = w64_from_f32_bits(amount_bits);
    let keep_bits = w64_to_f32_bits(w64_sub(w64_from_f32_bits(0x3f800000u), amount_exact));
    let keep_exact = w64_from_f32_bits(keep_bits);
    let alpha_exact = w64_from_f32_bits(bitcast<u32>(source.a));
    let rgb = vec3<f32>(
        bitcast<f32>(f32_blend_channel_bits(bitcast<u32>(source.r), bitcast<u32>(generated.r), alpha_exact, keep_exact, amount_exact)),
        bitcast<f32>(f32_blend_channel_bits(bitcast<u32>(source.g), bitcast<u32>(generated.g), alpha_exact, keep_exact, amount_exact)),
        bitcast<f32>(f32_blend_channel_bits(bitcast<u32>(source.b), bitcast<u32>(generated.b), alpha_exact, keep_exact, amount_exact))
    );
    textureStore(wide_output, position, vec4<f32>(rgb, source.a));
}
