precision mediump float;
varying highp vec4 v;
uniform mat2 m;
uniform vec4 u;
void main() {
vec2 q = v.zw + faceforward(m * v.xy, u.xy, v.xy);
gl_FragColor = vec4(q * 0.25 + 0.5, 0.0, 1.0);
}
