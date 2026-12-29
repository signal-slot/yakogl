precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform mat2 m2;
uniform mat3 m3;
void main() {
vec3 t0 = m3 * v.xyz;
vec3 t1 = u.x * t0;
gl_FragColor = vec4(distance(t1, v.wzz), refract(v.xy, v.zw, 0.5 * u.w), 1.0);
}
