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
if (smoothstep(0.1, 0.9, t0).x > 0.5) discard;
gl_FragColor = w;
}
