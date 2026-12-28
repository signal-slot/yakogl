precision mediump float;
varying vec4 v;
uniform vec2 s;
void main() {
    mat2 m = mat2(s.x, 0.5, v.w, s.y);
    gl_FragColor = vec4(m * v.xy + v.zw, m[1]);
}
