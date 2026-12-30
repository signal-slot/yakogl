precision highp float;
varying highp vec4 v;
uniform mat3 m;
void main() {
vec3 q = faceforward(m * v.xyz, v.yxz - 0.5, v.xyz);
gl_FragColor = vec4(q * 0.25 + 0.5, 1.0);
}
