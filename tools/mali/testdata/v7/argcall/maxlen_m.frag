precision mediump float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
varying vec2 fpos;
void main() {
    vec2 d = fpos - e;
    gl_FragColor = vec4(max(d.x, d.y) + length(max(d, 0.0)));
}
