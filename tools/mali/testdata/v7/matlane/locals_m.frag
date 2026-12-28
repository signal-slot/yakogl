precision mediump float;
varying vec4 v;
uniform vec4 u;
void main() {
    mat2 m = mat2(u.xy, v.xy);
    gl_FragColor = vec4(m * v.zw, m * u.zw);
}
