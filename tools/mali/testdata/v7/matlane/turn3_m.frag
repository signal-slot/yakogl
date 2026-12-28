precision mediump float;
varying vec4 v;
uniform float u;
void main() {
    float c = cos(u);
    float s = sin(u);
    mat3 m = mat3(c, s, 0.0, -s, c, 0.0, 0.0, 0.0, 1.0);
    gl_FragColor = vec4(m * v.xyz, v.w);
}
