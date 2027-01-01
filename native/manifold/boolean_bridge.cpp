// Independently authored AetherFlow ABI adapter; no Blender or GPL source.
#include "boolean_bridge.h"
#include "manifold/manifold.h"
#include <algorithm>
#include <cmath>
#include <limits>
#include <memory>
#include <vector>
using manifold::Manifold;
using manifold::MeshGL64;
namespace {
constexpr uint32_t kMaxInputFaces=8192;
constexpr uint32_t kMaxOutputFaces=32768;
constexpr uint32_t kMaxInputVertices=24576;
constexpr uint32_t kMaxOutputVertices=65536;
constexpr uint64_t kMaxFacePairs=16ull*1024*1024;
bool valid(const AfsBooleanMesh& m){
 if(!m.positions||!m.triangles||!m.corners||m.vertex_count<4||m.triangle_count<4||m.vertex_count>kMaxInputVertices||m.triangle_count>kMaxInputFaces)return false;
 for(uint64_t i=0;i<uint64_t(m.vertex_count)*3;++i)if(!std::isfinite(m.positions[i])||std::abs(m.positions[i])>100000.)return false;
 for(uint64_t i=0;i<uint64_t(m.triangle_count)*3;++i){
  if(m.triangles[i]>=m.vertex_count)return false;
  for(int j=0;j<5;++j)if(!std::isfinite(m.corners[i*5+j]))return false;
 }
 return true;
}
Manifold source(const AfsBooleanMesh& m,uint32_t id){
 MeshGL64 gl; gl.numProp=8;
 const uint64_t corners=uint64_t(m.triangle_count)*3;
 gl.vertProperties.reserve(corners*8);gl.triVerts.reserve(corners);
 std::vector<uint64_t> first(m.vertex_count,std::numeric_limits<uint64_t>::max());
 for(uint64_t i=0;i<corners;++i){
  auto index=m.triangles[i];
  const auto* p=m.positions+3*uint64_t(index);
  gl.vertProperties.insert(gl.vertProperties.end(),p,p+3);
  const auto* a=m.corners+i*5;gl.vertProperties.insert(gl.vertProperties.end(),a,a+5);
  gl.triVerts.push_back(i);
  if(first[index]==std::numeric_limits<uint64_t>::max())first[index]=i;
  else{gl.mergeFromVert.push_back(i);gl.mergeToVert.push_back(first[index]);}
 }
 gl.runIndex={0,corners};gl.runOriginalID={id};
 gl.faceID.resize(m.triangle_count);for(uint64_t i=0;i<m.triangle_count;++i)gl.faceID[i]=i;
 // No Merge() guessing, geometry repair or forced tolerance.
 return Manifold(gl);
}
uint64_t find(std::vector<uint64_t>& parent,uint64_t i){
 while(parent[i]!=i){parent[i]=parent[parent[i]];i=parent[i];}
 return i;
}
}
struct AfsBooleanResult{
 std::vector<double> positions,corners;
 std::vector<uint32_t> triangles,operand,face;
 double volume=0;
};
extern "C" int afs_manifold_boolean(const AfsBooleanMesh* a,const AfsBooleanMesh* b,uint32_t op,AfsBooleanResult** output){
 if(!output)return 1;*output=nullptr;
 if(!a||!b||op>2||!valid(*a)||!valid(*b)||uint64_t(a->triangle_count)*b->triangle_count>kMaxFacePairs)return 1;
 try{
  const uint32_t id=Manifold::ReserveIDs(2);
  const auto ma=source(*a,id),mb=source(*b,id+1);
  if(ma.Status()!=Manifold::Error::NoError||mb.Status()!=Manifold::Error::NoError)return 2;
  const auto result=op==0?ma+mb:op==1?ma-mb:ma^mb;
  if(result.Status()!=Manifold::Error::NoError)return 5;
  if(result.IsEmpty())return 3;
  if(result.NumTri()>kMaxOutputFaces||result.NumVert()>kMaxOutputVertices||result.NumPropVert()>3ull*kMaxOutputFaces)return 4;
  auto gl=result.GetMeshGL64(2); // normals are property channels after UV; back-side orientation corrected by upstream.
  if(gl.numProp!=8||gl.NumTri()!=result.NumTri()||gl.faceID.size()!=gl.NumTri()||gl.runIndex.size()!=gl.runOriginalID.size()+1||gl.runIndex.front()!=0||gl.runIndex.back()!=gl.triVerts.size()||gl.mergeFromVert.size()!=gl.mergeToVert.size())return 5;
  auto owner=std::make_unique<AfsBooleanResult>();owner->volume=result.Volume();
  if(!std::isfinite(owner->volume)||owner->volume<=0)return 5;
  std::vector<uint64_t> parent(gl.NumVert());for(uint64_t i=0;i<parent.size();++i)parent[i]=i;
  for(uint64_t i=0;i<gl.mergeFromVert.size();++i){
   auto from=gl.mergeFromVert[i],to=gl.mergeToVert[i];if(from>=parent.size()||to>=parent.size())return 5;
   // The upstream merge vectors are topological correspondence, not our approximation.
   parent[find(parent,from)]=find(parent,to);
  }
  std::vector<uint32_t> welded(parent.size(),std::numeric_limits<uint32_t>::max());
  size_t run=0;
  for(uint64_t i=0;i<gl.triVerts.size();++i){
   const uint64_t vi=gl.triVerts[i];if(vi>=parent.size())return 5;
   const uint64_t ri=find(parent,vi);
   const double* p=gl.vertProperties.data()+vi*8;
   const double* r=gl.vertProperties.data()+ri*8;
   for(int j=0;j<8;++j)if(!std::isfinite(p[j]))return 5;
   for(int j=0;j<3;++j)if(p[j]!=r[j])return 5; // no silent seam-position repair
   if(welded[ri]==std::numeric_limits<uint32_t>::max()){
    welded[ri]=uint32_t(owner->positions.size()/3);owner->positions.insert(owner->positions.end(),r,r+3);
   }
   owner->triangles.push_back(welded[ri]);owner->corners.insert(owner->corners.end(),p+3,p+8);
   if(i%3==0){
    while(run+1<gl.runOriginalID.size()&&i>=gl.runIndex[run+1])++run;
    if(run>=gl.runOriginalID.size()||gl.runIndex[run]%3||gl.runIndex[run+1]%3)return 5;
    const auto original=gl.runOriginalID[run];
    if(original!=id&&original!=id+1)return 5;
    const auto input=original==id?a:b;const auto f=gl.faceID[i/3];if(f>=input->triangle_count)return 5;
    owner->operand.push_back(original-id);owner->face.push_back(uint32_t(f));
   }
  }
  if(owner->positions.size()/3>kMaxOutputVertices)return 4;
  *output=owner.release();return 0;
 }catch(...){return 6;}
}
extern "C" void afs_manifold_free(AfsBooleanResult* p){delete p;}
extern "C" uint32_t afs_manifold_vertex_count(const AfsBooleanResult* p){return p?uint32_t(p->positions.size()/3):0;}
extern "C" uint32_t afs_manifold_triangle_count(const AfsBooleanResult* p){return p?uint32_t(p->triangles.size()/3):0;}
extern "C" double afs_manifold_volume(const AfsBooleanResult* p){return p?p->volume:0.;}
extern "C" int afs_manifold_copy(const AfsBooleanResult* p,double* pos,uint32_t* tris,double* corner,uint32_t* operand,uint32_t* face){
 if(!p||!pos||!tris||!corner||!operand||!face)return 1;
 std::copy(p->positions.begin(),p->positions.end(),pos);std::copy(p->triangles.begin(),p->triangles.end(),tris);
 std::copy(p->corners.begin(),p->corners.end(),corner);std::copy(p->operand.begin(),p->operand.end(),operand);std::copy(p->face.begin(),p->face.end(),face);return 0;
}
