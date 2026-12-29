precision mediump float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
varying vec2 fpos;
void main() {
    vec2 d = abs(fpos) - e;
    gl_FragColor = vec4(min(max(d.x, d.y), 0.0) + length(max(d, 0.0)) - k);
}
