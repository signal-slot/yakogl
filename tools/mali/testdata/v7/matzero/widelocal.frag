precision mediump float;
varying vec4 v;
uniform vec2 s;
void main() {
    highp mat2 m = mat2(s.x, 0.0, 0.0, s.y);
    highp vec2 r = m * v.xy;
    gl_FragColor = vec4(r + v.zw, m[1]);
}
