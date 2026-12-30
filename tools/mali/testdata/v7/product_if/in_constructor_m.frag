precision mediump float;
varying highp vec4 v;
uniform mat2 m;
void main() {
gl_FragColor = vec4(faceforward(m * (v.xy + v.zw), v.yx - 0.5, v.xy), 0.0, 1.0);
}
