precision mediump float;
varying vec4 v;
uniform vec3 s;
void main() {
    highp mat3 m = mat3(s, 0.0, 1.0, 0.0, v.xyz);
    highp vec3 r = m * v.yzw;
    gl_FragColor = vec4(r, 1.0);
}
