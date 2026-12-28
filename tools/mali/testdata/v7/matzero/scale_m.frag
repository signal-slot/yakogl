precision mediump float;
varying vec4 v;
uniform vec2 s;
void main() {
    gl_FragColor = vec4(mat2(s.x, 0.0, 0.0, s.y) * v.xy + v.zw, 0.0, 1.0);
}
