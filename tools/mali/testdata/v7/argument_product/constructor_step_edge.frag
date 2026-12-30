precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform int n;
uniform bool q;
uniform mat2 m2;
uniform mat3 m3;
vec4 r = vec4(0.0);
void main() {
vec2 t0 = abs(m2 * v.yw) * 0.3;
gl_FragColor = vec4(m2 * v.xy, step(t0, h.wx));
}
