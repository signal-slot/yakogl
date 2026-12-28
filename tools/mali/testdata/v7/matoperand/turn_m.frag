precision mediump float;
varying vec4 v;
uniform float u;
void main() {
    vec2 r = mat2(cos(u), sin(u), -sin(u), cos(u)) * v.xy;
    gl_FragColor = vec4(r, v.zw);
}
