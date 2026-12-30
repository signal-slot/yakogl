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
vec3 t0 = m3 * v.wzy;
gl_FragColor = vec4(h.z * 0.5, refract(normalize(w.xww), normalize(max(t0, 0.1)), h.w));
}
