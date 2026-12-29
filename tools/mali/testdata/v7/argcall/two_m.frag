precision mediump float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
varying vec2 fpos;
void main() {
    gl_FragColor = vec4(fpos.x * k + length(max(fpos, e) - min(fpos, g)));
}
