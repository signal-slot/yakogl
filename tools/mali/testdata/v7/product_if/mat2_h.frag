precision highp float;
varying highp vec4 v;
uniform mat2 m;
void main() {
vec2 q = faceforward(m * v.xy, v.yx - 0.5, v.xy);
gl_FragColor = vec4(q * 0.25 + 0.5, 0.0, 1.0);
}
