precision highp float;
varying highp vec4 v;
varying highp vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform mat3 m3;
uniform mat4 m4;
void main() {
vec4 t = m4 * u;
gl_FragColor = clamp(refract(v, normalize(mix(v.yzxw, w, t.w)), h.w), vec4(-0.7), vec4(0.9));
}
