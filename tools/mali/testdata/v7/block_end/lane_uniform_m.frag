precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
gl_FragColor = vec4(h.y, v.z * u.x, refract(v.xy, h.zw, v.w));
}
