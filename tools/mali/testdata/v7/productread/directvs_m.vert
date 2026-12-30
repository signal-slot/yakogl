precision mediump float;
attribute vec3 a;
uniform vec3 e;
uniform vec3 g;
uniform float k;
uniform mat3 m;
varying float c;
void main() {
    float r = 0.0;
    r += a.x * k + dot(faceforward((m * a), e, g), e);
    c = r;
    gl_Position = vec4(a.xy, 0.0, 1.0);
}
