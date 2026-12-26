/* nested arrays of structures whose outer one the link shortens: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct T { sampler2D a; float k; };
struct S { samplerCube c; T t[2]; };
uniform sampler2D u_first;
uniform S u_s[3];
uniform sampler2D u_last;
void main() { gl_FragColor = texture2D(u_s[1].t[0].a, v_uv) + texture2D(u_s[0].t[1].a, v_uv) * u_s[0].t[1].k + texture2D(u_last, v_uv); }
