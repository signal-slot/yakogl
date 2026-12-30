precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform mat3 m3;
uniform mat4 m4;
void main() {
vec4 t = m4 * exp2(v);
gl_FragColor = vec4(pow(abs(refract(v.xyz, normalize(mix(v.yzx, w.xyz, t.w)), h.w)) + 0.5, vec3(1.3)), 0.0);
}
