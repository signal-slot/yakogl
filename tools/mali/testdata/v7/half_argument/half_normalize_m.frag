precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
vec3 t = u.xyz * u.w;
gl_FragColor = vec4(refract(normalize(u.yzy), normalize(t), h.w), 1.0);
}
