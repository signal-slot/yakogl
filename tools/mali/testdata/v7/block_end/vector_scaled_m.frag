precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
gl_FragColor = vec4(m2 * (reflect(h.xy, v.zz) * v.x) + refract(v.xy, v.zw, h.w), 0.0, 1.0);
}
