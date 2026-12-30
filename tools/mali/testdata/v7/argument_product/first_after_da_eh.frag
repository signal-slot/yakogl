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
vec2 t0 = v.xz - m2 * h.xz;
gl_FragColor = vec4(m2 * w.xy, distance(abs(t0), v.xy), 1.0);
}
