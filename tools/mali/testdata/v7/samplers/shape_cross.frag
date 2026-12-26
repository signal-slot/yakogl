/* an array of structures each stage reads at another element: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct S { mediump sampler2D a; mediump sampler2D b; };
uniform S u_s[3];
void main() { gl_FragColor = texture2D(u_s[0].a, v_uv) + texture2D(u_s[0].b, v_uv); }
