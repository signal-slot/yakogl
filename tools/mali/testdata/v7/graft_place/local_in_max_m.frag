precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform mat2 m2;
uniform mat3 m3;
void main() {
vec2 t0 = m2 * v.xy;
vec2 t1 = u.x * max(t0, 0.1);
gl_FragColor = vec4(exp(clamp(t1, -2.0, 2.0)), faceforward(v.xz, v.yz, u.zx));
}
