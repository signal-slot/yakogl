precision mediump float;
varying vec4 v;
uniform float u;
void main() {
    mat2 m = mat2(cos(u), sin(u), -sin(u), cos(u));
    gl_FragColor = vec4(m * v.xy, m * v.zw);
}
