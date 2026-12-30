precision highp float;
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
gl_FragColor.xy = m2 * w.xy + vec2(smoothstep(h.xy, h.zw, t0).x);
}
