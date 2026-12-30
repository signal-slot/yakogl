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
vec2 t1 = m2 * w.yx;
gl_FragColor = vec4(smoothstep(h.xy, t0, v.xy).y, step(w.zy, max(t1, 0.1)), 1.0);
}
