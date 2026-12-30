precision mediump float;
varying highp vec4 v;
varying highp vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform int n;
uniform bool q;
uniform mat2 m2;
uniform mat3 m3;
uniform sampler2D s0;
void main() {
vec2 t0 = m2 * v.yw;
if (smoothstep(h.xy, h.zw, t0).x > 0.5) discard;
gl_FragColor = w;
}
