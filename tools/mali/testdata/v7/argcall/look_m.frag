precision mediump float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
varying vec2 fpos;
uniform sampler2D s;
void main() {
    gl_FragColor = vec4(fpos.x * k + length(texture2D(s, fpos).xy));
}
