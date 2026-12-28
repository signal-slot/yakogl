precision mediump float;
varying vec4 v;
uniform float u;
void main() {
    mat2 m = mat2(1.0, 0.0, 0.0, 1.0);
    if (u > 0.5)
        m = mat2(0.0, 1.0, -1.0, 0.0);
    gl_FragColor = vec4(m * v.xy, m * v.zw);
}
