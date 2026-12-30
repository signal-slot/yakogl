precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
gl_FragColor = vec4(v.y, h.z * 0.5, v.x > 0.3 ? v.zw : h.xy * v.w);
}
