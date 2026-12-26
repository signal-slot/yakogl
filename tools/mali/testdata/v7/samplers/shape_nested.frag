/* sampler arrays in an array of structures in an array of structures, read in part: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct T { sampler2D a[2]; float k; };
struct S { samplerCube c; T t[2]; };
uniform sampler2D u_first;
uniform S u_s[2];
uniform sampler2D u_last;
void main() { gl_FragColor = texture2D(u_s[1].t[0].a[1], v_uv) + texture2D(u_s[0].t[1].a[0], v_uv) * u_s[0].t[1].k + texture2D(u_last, v_uv); }
