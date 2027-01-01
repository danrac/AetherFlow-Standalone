//! Bounded, explicitly diffuse Wavefront material import.
//! Each usemtl region is a native mesh with original per-corner attributes.
//! Plain OBJ bypasses this adapter unchanged.
use super::*;
use std::path::Component;

const OBJ_LIMIT:usize=16*1024*1024;
const MTL_LIMIT:usize=1024*1024;
const TEXTURE_LIMIT:usize=32*1024*1024;
const LIB_LIMIT:usize=16;
fn obj_error(message:impl AsRef<str>)->Error{
    crate::error("OBJ_IMPORT","OBJ material import",message.as_ref())
}
fn obj_unsupported(message:impl AsRef<str>)->Error{
    crate::error("UNSUPPORTED_FEATURE","OBJ material import",message.as_ref())
}
fn read_bounded(path:&Path,max:usize)->Result<Vec<u8>>{
    let before=fs::metadata(path).map_err(|e|obj_error(format!("Cannot read selected resource: {e}")))?;
    if !before.is_file()||before.len()>max as u64{return Err(obj_error("Resource exceeds file bound or is not a regular file"));}
    let mut bytes=vec![];
    let mut file=File::open(path).map_err(io_error)?;
    Read::by_ref(&mut file).take((max+1) as u64).read_to_end(&mut bytes).map_err(io_error)?;
    let after=file.metadata().map_err(io_error)?;
    if bytes.len()>max||bytes.len() as u64!=before.len()||after.len()!=before.len()||after.modified().map_err(io_error)?!=before.modified().map_err(io_error)?{
        return Err(obj_error("Resource changed during import"));
    }
    Ok(bytes)
}
fn reference(root:&Path,base:&Path,relative:&str)->Result<PathBuf>{
    let path=Path::new(relative);
    if relative.is_empty()||relative.starts_with('-')||relative.contains(['\\',':','\0','"','\''])||path.is_absolute(){
        return Err(obj_unsupported("Material and texture references must be unquoted relative local paths"));
    }
    let mut result=base.to_path_buf();
    for c in path.components(){
        match c{
            Component::Normal(name)=>result.push(name),
            Component::CurDir=>continue,
            _=>return Err(obj_unsupported("Parent-directory traversal or absolute material reference")),
        }
        let metadata=fs::symlink_metadata(&result).map_err(|_|obj_error(format!("Missing local material/texture reference: {relative}")))?;
        if metadata.file_type().is_symlink(){return Err(obj_unsupported("Symbolic links in OBJ material dependencies are refused"));}
    }
    let result=result.canonicalize().map_err(io_error)?;
    if !result.starts_with(root)||!result.is_file(){return Err(obj_unsupported("Material dependency must be a regular file inside the selected OBJ directory"));}
    Ok(result)
}
fn lines(text:&str)->impl Iterator<Item=(usize,&str,&str)>{
    text.lines().enumerate().filter_map(|(line,text)|{
        let text=text.split('#').next()?.trim();
        if text.is_empty(){return None;}
        let end=text.find(char::is_whitespace).unwrap_or(text.len());
        Some((line+1,&text[..end],text[end..].trim()))
    })
}
fn nums<const N:usize>(text:&str,label:&str,line:usize)->Result<[f64;N]>{
    let values=text.split_whitespace().map(str::parse::<f64>).collect::<std::result::Result<Vec<_>,_>>()
        .map_err(|_|obj_error(format!("Invalid {label}, line {line}")))?;
    let values:[f64;N]=values.try_into().map_err(|_|obj_error(format!("Expected {N} numeric components for {label}, line {line}")))?;
    if values.iter().any(|x|!x.is_finite()){return Err(obj_error(format!("Nonfinite {label}, line {line}")));}
    Ok(values)
}
fn rgb(text:&str,label:&str,line:usize)->Result<[f64;3]>{
    let c=nums::<3>(text,label,line)?;
    if c.iter().any(|x|!(0. ..=1.).contains(x)){return Err(obj_error(format!("{label} must be RGB coefficients in [0,1], line {line}")));}
    Ok(c)
}
#[derive(Default)]
struct Mtl{
    kd:Option<[f64;3]>,
    ka:Option<[f64;3]>,
    ks:Option<[f64;3]>,
    illum:Option<u32>,
    map:Option<(PathBuf,Address)>,
    properties:BTreeSet<String>,
}
impl Mtl{
    fn validate(&self,name:&str)->Result<()>{
        let kd=self.kd.unwrap_or([1.;3]);
        if self.kd.is_none()&&self.map.is_none(){return Err(obj_error(format!("Material {name} has neither Kd nor map_Kd")));}
        if self.ks.is_some_and(|rgb|rgb!=[0.;3])||self.illum.is_some_and(|n|!matches!(n,1|2)){
            return Err(obj_unsupported(format!("Material {name}: only diffuse illum 1 or 2 with zero specular is supported; specular/illumination models are not converted to PBR")));
        }
        if self.ka.is_some_and(|v|v!=kd){
            return Err(obj_unsupported(format!("Material {name}: independent Ka ambient color is not supported; use matching Kd or omit Ka")));
        }
        Ok(())
    }
}
fn read_materials(root:&Path,libs:&[String])->Result<BTreeMap<String,Mtl>>{
    let mut result:BTreeMap<String,Mtl>=BTreeMap::new();
    let mut seen=BTreeSet::new();
    for lib in libs{
        let file=reference(root,root,lib)?;
        if !file.extension().is_some_and(|v|v.eq_ignore_ascii_case("mtl")){
            return Err(obj_unsupported("mtllib must name a local .mtl file"));
        }
        if !seen.insert(file.clone()){continue;}
        let bytes=read_bounded(&file,MTL_LIMIT)?;
        let text=std::str::from_utf8(&bytes).map_err(|_|obj_error("MTL must be UTF-8 text"))?;
        let mut active=None::<String>;
        for (line,key,value) in lines(text){
            if key=="newmtl"{
                if value.is_empty()||value.len()>128||result.len()>=MATERIAL_LIMIT||result.contains_key(value){
                    return Err(obj_error(format!("Missing, repeated or excessive newmtl, line {line}")));
                }
                result.insert(value.to_owned(),Mtl::default());
                active=Some(value.to_owned());continue;
            }
            let name=active.as_ref().ok_or_else(||obj_error(format!("MTL property before newmtl, line {line}")))?;
            let material=result.get_mut(name).unwrap();
            if !material.properties.insert(key.to_owned()){return Err(obj_error(format!("Duplicate {key} for {name}")));}
            match key{
                "Kd"=>material.kd=Some(rgb(value,key,line)?),
                "Ka"=>material.ka=Some(rgb(value,key,line)?),
                "Ks"=>material.ks=Some(rgb(value,key,line)?),
                "illum"=>material.illum=Some(value.parse().map_err(|_|obj_error("Invalid illum"))?),
                "d"|"Tr"=>{
                    let [v]=nums::<1>(value,key,line)?;
                    if v!=if key=="d"{1.}else{0.}{return Err(obj_unsupported(format!("Material {name}: transparency/dissolve is not supported; opaque only")));}
                }
                // These parameters are inactive for the accepted opaque
                // diffuse, zero-specular model. Validate but never invent PBR.
                "Ns"=>{let [v]=nums::<1>(value,key,line)?;if !(0. ..=1000.).contains(&v){return Err(obj_error("Ns outside [0,1000]"));}}
                "Ni"=>{let [v]=nums::<1>(value,key,line)?;if !(0.001..=10.).contains(&v){return Err(obj_error("Ni outside accepted bounds"));}}
                "Tf"=>{if rgb(value,key,line)?!=[1.;3]{return Err(obj_unsupported("Colored transmission filter is not supported"));}}
                "Ke"=>{if rgb(value,key,line)?!=[0.;3]{return Err(obj_unsupported("MTL emissive coefficient is not supported"));}}
                "map_Kd"=>{
                    let (address,relative)=if let Some(opts)=value.strip_prefix("-clamp "){
                        let mut tokens=opts.splitn(2,char::is_whitespace);
                        let address=match tokens.next(){Some("on")=>Address::Clamp,Some("off")=>Address::Repeat,_=>return Err(obj_error("map_Kd -clamp must be on or off"))};
                        (address,tokens.next().unwrap_or("").trim())
                    }else{(Address::Repeat,value)};
                    material.map=Some((reference(root,file.parent().unwrap(),relative)?,address));
                }
                other=>return Err(obj_unsupported(format!("Material {name}: unsupported MTL property {other}, line {line}"))),
            }
        }
    }
    // Validate all declared materials, not just rendered parts.
    for (name,m) in &result{m.validate(name)?;}
    Ok(result)
}

#[derive(Clone,Copy)]
struct Corner{pos:usize,uv:Option<usize>,normal:Option<usize>}
type Face=Vec<Corner>;
struct Obj{
    vertices:Vec<String>,
    uvs:Vec<String>,
    normals:Vec<String>,
    groups:Vec<(String,Vec<Face>)>,
    libs:Vec<String>,
}
fn index(s:&str,count:usize,line:usize)->Result<usize>{
    let raw=s.parse::<i64>().map_err(|_|obj_error(format!("Invalid OBJ index at line {line}")))?;
    let i=if raw>0{raw-1}else{count as i64+raw};
    if raw==0||i<0||i>=count as i64{return Err(obj_error(format!("OBJ index outside available attributes, line {line}")));}
    Ok(i as usize)
}
fn parse_obj(text:&str)->Result<Obj>{
    let mut obj=Obj{vertices:vec![],uvs:vec![],normals:vec![],groups:vec![],libs:vec![]};
    let mut active=None::<usize>;
    let mut groups=BTreeMap::<String,usize>::new();
    let mut triangles=0usize;let mut smoothing=false;
    for (line,key,value) in lines(text){
        match key{
            "mtllib"=>{
                if value.is_empty()||obj.libs.len()>=LIB_LIMIT{return Err(obj_error("Missing or too many mtllib declarations"));}
                obj.libs.push(value.into());
            }
            "usemtl"=>{
                if value.is_empty()||value.len()>128{return Err(obj_error("Missing or oversized usemtl name"));}
                let i=if let Some(i)=groups.get(value){*i}else{
                    if obj.groups.len()>=PART_LIMIT{return Err(obj_error("Too many material groups"));}
                    let i=obj.groups.len();groups.insert(value.into(),i);obj.groups.push((value.into(),vec![]));i
                };
                active=Some(i);
            }
            "v"|"vn"|"vt"=>{
                // Allow invariant homogeneous/UV third coordinates, but
                // refuse meaningful unsupported dimensions rather than strip.
                let count=value.split_whitespace().count();
                if key=="vt"{
                    if count==3{let v=nums::<3>(value,key,line)?;if v[2]!=0.{return Err(obj_unsupported("Nonzero third texture coordinate is not supported"));}}
                    else{let _=nums::<2>(value,key,line)?;}
                }else if key=="v"&&count==4{
                    let v=nums::<4>(value,key,line)?;
                    if v[3]!=1.{return Err(obj_unsupported("Non-unit homogeneous OBJ position is not supported"));}
                }else{let _=nums::<3>(value,key,line)?;}
                let target=match key{"v"=>&mut obj.vertices,"vn"=>&mut obj.normals,_=>&mut obj.uvs};
                if target.len()>=VERTEX_LIMIT{return Err(obj_error("OBJ attribute count limit exceeded"));}
                target.push(format!("{key} {value}\n"));
            }
            "f"=>{
                let group=active.ok_or_else(||obj_error(format!("Face without usemtl in material-bearing OBJ, line {line}")))?;
                let mut corners=vec![];
                for field in value.split_whitespace(){
                    if corners.len()>TRIANGLE_LIMIT+2{return Err(obj_error("OBJ polygon exceeds triangle bound"));}
                    let p=field.split('/').collect::<Vec<_>>();
                    if p.len()>3{return Err(obj_error("Invalid OBJ face corner"));}
                    let pos=index(p[0],obj.vertices.len(),line)?;
                    let uv=p.get(1).filter(|s|!s.is_empty()).map(|s|index(s,obj.uvs.len(),line)).transpose()?;
                    let normal=p.get(2).filter(|s|!s.is_empty()).map(|s|index(s,obj.normals.len(),line)).transpose()?;
                    corners.push(Corner{pos,uv,normal});
                }
                if corners.len()<3{return Err(obj_error("OBJ polygon requires at least three corners"));}
                if smoothing&&corners.iter().any(|c|c.normal.is_none()){
                    return Err(obj_unsupported("Active OBJ smoothing group needs explicit vertex normals"));
                }
                triangles+=corners.len()-2;
                if triangles>TRIANGLE_LIMIT{return Err(obj_error("Total imported triangles exceed 65,536"));}
                obj.groups[group].1.push(corners);
            }
            "o"|"g"=>{}, // imported as static material groups, not the original object hierarchy
            "s"=>{smoothing=!matches!(value,"off"|"0");}
            other=>return Err(obj_unsupported(format!("Unsupported material-bearing OBJ statement {other}, line {line}"))),
        }
    }
    if obj.libs.is_empty()||obj.groups.is_empty()||obj.groups.iter().all(|(_,f)|f.is_empty()){
        return Err(obj_error("Expected mtllib, usemtl and material-bound polygon faces"));
    }
    Ok(obj)
}
/// Emit only the referenced position/UV/normal indices for one material.
/// Preserve the native face corner ordering and polygons without merging
/// normal/UV seams, resolving negative indices at the original face line.
fn group_bytes(obj:&Obj,faces:&[Face])->Result<(Vec<u8>,bool,bool,usize)>{
    let mut v=BTreeMap::new();let mut t=BTreeMap::new();let mut n=BTreeMap::new();
    let mut out=String::new();let mut polygons=String::new();
    let mut remap=|map:&mut BTreeMap<usize,usize>,values:&[String],i:usize|{
        let next=map.len()+1;
        *map.entry(i).or_insert_with(||{out.push_str(&values[i]);next})
    };
    for face in faces{
        polygons.push('f');
        for c in face{
            let a=remap(&mut v,&obj.vertices,c.pos);
            let b=c.uv.map(|i|remap(&mut t,&obj.uvs,i));
            let d=c.normal.map(|i|remap(&mut n,&obj.normals,i));
            use std::fmt::Write as _;
            match(b,d){
                (Some(b),Some(d))=>write!(&mut polygons," {a}/{b}/{d}").unwrap(),
                (Some(b),None)=>write!(&mut polygons," {a}/{b}").unwrap(),
                (None,Some(d))=>write!(&mut polygons," {a}//{d}").unwrap(),
                (None,None)=>write!(&mut polygons," {a}").unwrap(),
            }
        }
        polygons.push('\n');
    }
    drop(remap);
    out.push_str(&polygons);
    if out.len()>OBJ_LIMIT{return Err(obj_error("Material part exceeds native OBJ 16 MiB limit"));}
    Ok((out.into_bytes(),faces.iter().flatten().all(|c|c.uv.is_some()),faces.iter().flatten().any(|c|c.normal.is_some()),v.len()))
}
fn texture(path:&Path)->Result<DynamicImage>{
    let bytes=read_bounded(path,TEXTURE_LIMIT)?;
    let format=image::guess_format(&bytes).map_err(io_error)?;
    if !matches!(format,ImageFormat::Png|ImageFormat::Jpeg){return Err(obj_unsupported("map_Kd supports local PNG/JPEG images only"));}
    let mut reader=ImageReader::with_format(Cursor::new(bytes),format);
    let mut limits=Limits::default();limits.max_image_width=Some(IMAGE_DIM_LIMIT);limits.max_image_height=Some(IMAGE_DIM_LIMIT);limits.max_alloc=Some(128*1024*1024);
    reader.limits(limits);
    let image=reader.decode().map_err(|e|obj_error(format!("Cannot decode map_Kd: {e}")))?;
    if image.color().has_alpha()&&image.to_rgba16().pixels().any(|p|p.0[3]!=65535){
        return Err(obj_unsupported("map_Kd has non-opaque alpha; explicit transparency is not supported"));
    }
    Ok(match image{DynamicImage::ImageRgb16(_)|DynamicImage::ImageRgba16(_)=>DynamicImage::ImageRgb16(image.to_rgb16()),_=>DynamicImage::ImageRgb8(image.to_rgb8())})
}

pub fn prepare_obj_mtl(path:&Path,directory:&Path)->Result<Option<Prepared>>{
    let bytes=read_bounded(path,OBJ_LIMIT)?;
    let text=std::str::from_utf8(&bytes).map_err(|_|obj_error("OBJ must be UTF-8 text"))?;
    if !lines(text).any(|(_,key,_)|matches!(key,"mtllib"|"usemtl")){return Ok(None);}
    if fs::symlink_metadata(path).map_err(io_error)?.file_type().is_symlink(){return Err(obj_unsupported("Material-bearing OBJ must be selected directly, not through a symlink"));}
    let root=path.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new(".")).canonicalize().map_err(io_error)?;
    let obj=parse_obj(text)?;
    let library=read_materials(&root,&obj.libs)?;
    // Preflight names first; a bad reference cannot create partial assets.
    for (name,_) in &obj.groups{if !library.contains_key(name){return Err(obj_error(format!("usemtl names missing material {name}")));}}
    let name=path.file_stem().unwrap_or_default().to_string_lossy().chars().take(64).collect::<String>();
    let mut managed=Managed{directory,paths:vec![],written:0,keep:false};
    let mut meshes=vec![];let mut assets=vec![];let mut bounds=vec![];
    let mut bindings=BTreeMap::new();let mut materials=vec![];let mut vertices=0usize;
    for (material_name,faces) in &obj.groups{
        if faces.is_empty(){continue;}
        let (geometry,has_uv,imported_normals,count)=group_bytes(&obj,faces)?;
        vertices+=count;
        if vertices>VERTEX_LIMIT{return Err(obj_error("Total material-group vertices exceed 100,000"));}
        let definition=&library[material_name];
        let mut surface=Surface{color:definition.kd.unwrap_or([1.;3]),specular:0.,roughness:1.,..Surface::default()};
        if let Some((path,address))=&definition.map{
            if !has_uv{return Err(obj_error(format!("Material {material_name}: map_Kd requires UVs on every face corner")));}
            surface.texture=Some(write_asset(&mut managed,&mut assets,format!("{name} · {material_name} Diffuse"),texture(path)?)?);
            surface.mapping.address=*address;
        }
        let id=uid("obj-material");
        materials.push((id.clone(),Material{name:material_name.chars().take(64).collect(),surface,graph:None}));
        let source=uid("obj-mesh");let file=managed.write(&source,"obj",&geometry)?;
        let parsed=crate::media::mesh_geometry(Path::new(&file))?;
        let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
        for v in &parsed.0{for i in 0..3{lo[i]=lo[i].min(v[i] as f64);hi[i]=hi[i].max(v[i] as f64);}}
        bounds.push((source.clone(),lo,hi));
        let label=if obj.groups.iter().filter(|(_,f)|!f.is_empty()).count()>1{format!("{name} · {material_name}")}else{name.clone()};
        meshes.push(item(source.clone(),label,"mesh",file,[ASSEMBLY_MESH_SIZE;2]));
        bindings.insert(source,MeshDefault{material:id,imported_normals});
    }
    finish_parts(&name,"obj-assembly",meshes,assets,bounds,bindings,materials,managed).map(Some)
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{document::Time,editor,session::{Command,Session}};
    struct Temp(PathBuf);
    impl Temp{fn new()->Self{let p=std::env::temp_dir().join(uid("obj-mtl-test"));fs::create_dir(&p).unwrap();Self(p)}}
    impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    const OBJ:&str="mtllib Materials.mtl\n";
    const GEOMETRY:&str="v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 3 0 0\nv 5 0 0\nv 5 1 0\nv 3 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n";
    const FACES:&str="usemtl Scarlet\nf 1/1/1 2/2/1 3/3/1 4/4/1\nusemtl Blue\nf -4/-4/-1 -3/-3/-1 -2/-2/-1 -1/-1/-1\n";
    const MTL:&str="newmtl Scarlet\nKd 1 1 1\nKs 0 0 0\nillum 1\nmap_Kd -clamp on Scarlet.png\nnewmtl Blue\nKd 0.5 1 1\nKs 0 0 0\nillum 2\nd 1\nmap_Kd Blue.png\n";
    fn fixture(root:&Path)->PathBuf{
        let path=root.join("Material Groups.obj");
        fs::write(&path,format!("{OBJ}{GEOMETRY}{FACES}")).unwrap();
        fs::write(root.join("Materials.mtl"),MTL).unwrap();
        image::RgbImage::from_pixel(2,2,image::Rgb([220,35,20])).save(root.join("Scarlet.png")).unwrap();
        image::RgbImage::from_pixel(2,2,image::Rgb([20,45,220])).save(root.join("Blue.png")).unwrap();
        path
    }
    #[test]
    fn obj_mtl_groups_preserve_indices_uv_normals_native_material_and_undo(){
        let temp=Temp::new();let path=fixture(&temp.0);
        let directory=temp.0.join("managed");
        let pending=crate::media::PreparedImport::prepare(&path,&directory).unwrap();
        let original=editor::blank();
        let (doc,source,ids)=pending.install(&original).unwrap();
        assert_eq!(ids.len(),5,"two mesh sources, root, two images");
        let parts=assembly_parts(&doc,&source).unwrap().unwrap();
        assert_eq!(parts.len(),2);
        for (p,x,scale) in [(&parts[0],-131.072,0.2),(&parts[1],98.304,0.4)]{
            assert!((p.offset[0]-x).abs()<1e-9);
            assert!((p.scale-scale).abs()<1e-9);
            let asset=doc.assets.iter().find(|a|a.id==p.source).unwrap();
            let path=Path::new(asset.path.as_ref().unwrap());
            let mesh=crate::media::mesh_geometry(path).unwrap();
            assert_eq!(mesh.0.len(),4);assert_eq!(mesh.1,vec![[0,1,2],[0,2,3]]);
            assert_eq!(crate::media::mesh_uvs(path).unwrap()[0],Some([[0.,0.],[1.,0.],[1.,1.]]));
            assert_eq!(crate::media::mesh_normals(path).unwrap()[0],Some([[0.,0.,1.];3]));
        }
        let (parent,Command::ReplaceDocument{document:scene})=editor::instance_at(&doc,&source,0).unwrap()else{panic!()};
        let children:Vec<_>=parts.iter().map(|p|scene.composition().layers.iter().find(|l|l.source.as_deref()==Some(p.source.as_str())).unwrap()).collect();
        for (child,color,address) in [(children[0],[1.,1.,1.],Address::Clamp),(children[1],[0.5,1.,1.],Address::Repeat)]{
            assert_eq!(crate::parenting3d::link(&scene,&child.id).unwrap().parent.as_deref(),Some(parent.as_str()));
            let surface=crate::lighting::surface(&scene,&child.id).unwrap();
            assert_eq!(surface.color,color);assert_eq!(surface.mapping.address,address);
            assert_eq!(surface.specular,0.);assert!(surface.texture.is_some()&&surface.imported_normals);
        }
        assert_ne!(children[0].material,children[1].material);
        let mut session=Session::new(original.clone()).unwrap();
        let rev=session.apply(session.revision(),&[Command::ReplaceDocument{document:doc.clone()}]).unwrap();
        let rev=session.apply(rev,&[Command::ReplaceDocument{document:scene.clone()}]).unwrap();
        let rev=session.undo(rev).unwrap();assert_eq!(session.snapshot().document,doc);
        let rev=session.undo(rev).unwrap();assert_eq!(session.snapshot().document,original);
        let rev=session.redo(rev).unwrap();session.redo(rev).unwrap();
        assert_eq!(session.snapshot().document,scene);pending.commit();
        let file=temp.0.join("Roundtrip.afp");fs::write(&file,crate::storage::project_bytes(&scene,&file).unwrap()).unwrap();
        assert_eq!(crate::storage::open(&file).unwrap(),scene);
    }
    #[test]
    fn obj_mtl_refuses_unsafe_missing_and_unsupported_without_managed_leaks(){
        let temp=Temp::new();let path=fixture(&temp.0);let directory=temp.0.join("managed");
        for replacement in [
            MTL.replace("Blue.png","../outside.png"),
            MTL.replace("Blue.png","/tmp/outside.png"),
            MTL.replace("Blue.png","https://example.org/a.png"),
            MTL.replace("Blue.png","missing.png"),
            MTL.replace("d 1","d 0.3"),
            MTL.replace("illum 2","illum 4"),
            MTL.replace("map_Kd Blue.png","map_bump Blue.png"),
        ]{
            fs::write(temp.0.join("Materials.mtl"),replacement).unwrap();
            assert!(prepare_obj_mtl(&path,&directory).is_err());
            assert!(!directory.exists()||fs::read_dir(&directory).unwrap().next().is_none());
        }
        #[cfg(unix)]{
            std::os::unix::fs::symlink(temp.0.join("Blue.png"),temp.0.join("link.png")).unwrap();
            fs::write(temp.0.join("Materials.mtl"),MTL.replace("Blue.png","link.png")).unwrap();
            assert!(prepare_obj_mtl(&path,&directory).is_err());
        }
        fs::write(temp.0.join("Materials.mtl"),MTL).unwrap();
        // Second material has a decode failure after first material files staged.
        fs::write(temp.0.join("Blue.png"),b"not an image").unwrap();
        assert!(prepare_obj_mtl(&path,&directory).is_err());assert!(fs::read_dir(&directory).unwrap().next().is_none());
    }
    #[test]
    fn obj_bare_import_unchanged_and_single_mtl_is_plain_editable_mesh(){
        let temp=Temp::new();let path=fixture(&temp.0);let directory=temp.0.join("managed");
        fs::write(&path,format!("{GEOMETRY}f 1/1/1 2/2/1 3/3/1 4/4/1\n")).unwrap();
        assert!(prepare_obj_mtl(&path,&directory).unwrap().is_none());
        let pending=crate::media::PreparedImport::prepare(&path,&directory).unwrap();
        let (doc,source,ids)=pending.install(&editor::blank()).unwrap();
        assert_eq!(ids.len(),1);assert!(!has_source(&doc,&source));assert!(!has_assembly(&doc,&source));drop(pending);
        fs::write(&path,format!("{OBJ}{GEOMETRY}usemtl Scarlet\nf 1/1/1 2/2/1 3/3/1 4/4/1\n")).unwrap();
        let pending=crate::media::PreparedImport::prepare(&path,&directory).unwrap();
        let (doc,source,ids)=pending.install(&editor::blank()).unwrap();
        assert_eq!(ids.len(),2);assert!(has_source(&doc,&source));assert!(!has_assembly(&doc,&source));drop(pending);
        assert_eq!(fs::read_dir(&directory).unwrap().count(),0);
    }
    #[test]
    #[ignore="native GPU material-bearing OBJ render"]
    fn obj_mtl_native_two_group_texture_pixels_and_reopen(){
        use crate::{export,render};
        let temp=Temp::new();let path=fixture(&temp.0);
        let prepared=prepare_obj_mtl(&path,&temp.0.join("managed")).unwrap().unwrap();
        let mut base=editor::blank();base.composition_mut().width=640;base.composition_mut().height=360;
        let doc=prepared.install(&base).unwrap();
        let (_,Command::ReplaceDocument{document:scene})=editor::instance_at(&doc,&prepared.source,0).unwrap()else{panic!()};
        let rgba=|d:&Document|{
            let frame=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap();
            export::gpu_image_bytes(&frame,export::ImageFormat::Png8,None,&std::sync::atomic::AtomicBool::new(false)).unwrap()
        };
        let raw=rgba(&scene);let pixels=image::load_from_memory(&raw).unwrap().to_rgba8();
        let bg=*pixels.get_pixel(0,0);
        let mut colors=[0;2];
        for (x,_,p) in pixels.enumerate_pixels(){
            if *p!=bg&&x<320&&p.0[0]>p.0[2].saturating_add(20){colors[0]+=1;}
            if *p!=bg&&x>=320&&p.0[2]>p.0[0].saturating_add(20){colors[1]+=1;}
        }
        assert!(colors.iter().all(|n|*n>500),"actual separated red/blue textures: {colors:?}");
        let parts=assembly_parts(&scene,&prepared.source).unwrap().unwrap();
        let right=scene.composition().layers.iter().find(|l|l.source.as_deref()==Some(parts[1].source.as_str())).unwrap();
        let surface=crate::lighting::surface(&scene,&right.id).unwrap();
        assert_eq!(surface.model,Model::Conventional);
        assert_eq!(surface.specular,0.);
        // Keep the exact diffuse tint/lighting/geometry; remove ONLY its
        // shared base image. The other material's pixels must be unchanged.
        let id=right.material.as_deref().unwrap();
        let mut named=materials::get(&scene,id).unwrap();
        named.surface.texture=None;
        named.surface.mapping=Mapping::default(); // inactive without an image
        let flat=materials::set(&scene,id,Some(named)).unwrap();
        let flat_raw=rgba(&flat);
        let flat_pixels=image::load_from_memory(&flat_raw).unwrap().to_rgba8();
        let mut changes=[0;2];
        for (x,y,p) in pixels.enumerate_pixels(){
            let q=flat_pixels.get_pixel(x,y);
            assert_eq!(p.0[3],q.0[3],"base image removal cannot alter opaque coverage");
            if p!=q{changes[usize::from(x>=320)]+=1;}
        }
        assert!(changes[1]>500&&changes[0]==0,"right-only base image A/B: {changes:?}");
        let file=temp.0.join("Roundtrip.afp");fs::write(&file,crate::storage::project_bytes(&scene,&file).unwrap()).unwrap();
        assert_eq!(rgba(&crate::storage::open(&file).unwrap()),raw);
        if let Some(dir)=std::env::var_os("AETHERFLOW_GLB_PROOF_DIR"){let dir=PathBuf::from(dir);fs::create_dir_all(&dir).unwrap();fs::write(dir.join("OBJ-MTL-assembly.png"),raw).unwrap();fs::write(dir.join("OBJ-MTL-right-base-map-off.png"),flat_raw).unwrap();}
    }
}
