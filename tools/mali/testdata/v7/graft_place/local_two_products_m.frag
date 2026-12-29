precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform mat2 m2;
uniform mat3 m3;
void main() {
vec2 t0 = m2 * v.xy;
vec2 t1 = u.x * t0;
vec2 t2 = m2 * v.zw;
gl_FragColor = vec4(smoothstep(vec2(-0.5), vec2(1.5), t1), faceforward(t2, v.yz, u.zx));
}
