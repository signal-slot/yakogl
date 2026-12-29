precision mediump float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
varying vec2 fpos;
void main() {
    vec2 t = fpos - e;
    gl_FragColor = vec4(fpos.x * k + length(mix(t, g, k)));
}
