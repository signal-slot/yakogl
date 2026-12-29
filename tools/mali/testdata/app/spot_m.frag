precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
struct Light { vec3 pos; vec3 dir; vec3 col; float cut; float outer; }; uniform Light L[2]; uniform sampler2D tex;
vec3 lit(Light l, vec3 n) { vec3 d=l.pos-v_p; float r=length(d); d/=r; float t=dot(d,-l.dir); float e=clamp((t-l.outer)/(l.cut-l.outer),0.0,1.0); return l.col*max(dot(n,d),0.0)*e/(1.0+0.1*r*r); }
void main() { vec3 n=normalize(v_n); vec3 s=vec3(0.1); for(int i=0;i<2;i++) s+=lit(L[i],n); vec4 t=texture2D(tex,v_uv); if(t.a<0.5) discard; gl_FragColor=vec4(t.rgb*s,t.a); }
