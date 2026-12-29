precision highp float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
uniform mat2 m;
uniform sampler2D s;
varying vec2 fpos;
void main() {
    gl_FragColor = vec4(fpos.x * k + dot(faceforward(m * fpos, e, g), e));
}
