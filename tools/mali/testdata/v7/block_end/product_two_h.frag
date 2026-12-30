precision highp float;
varying highp vec4 v;
varying highp vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform mat3 m3;
uniform mat4 m4;
void main() {
vec4 t = m4 * v;
vec3 s = m3 * w.xyz;
gl_FragColor = vec4(abs(refract(normalize(s), normalize(mix(v.yzx, w.xyz, t.w)), h.w)), 1.0);
}
