precision mediump float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
varying vec2 fpos;
void main() {
    vec2 n = normalize(floor(fpos * 8.0));
    gl_FragColor = vec4(n * k, dot(normalize(fract(fpos)), n), 1.0);
}
