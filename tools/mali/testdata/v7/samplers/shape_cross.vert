/* an array of structures each stage reads at another element: a shape written for this set */
struct S { mediump sampler2D a; mediump sampler2D b; };
attribute vec4 pos;
uniform S u_s[3];
varying vec2 v_uv;
void main() { gl_Position = pos; v_uv = pos.xy + texture2D(u_s[1].b, pos.xy).xy; }
