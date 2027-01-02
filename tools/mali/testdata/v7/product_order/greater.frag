precision highp float;
varying highp vec4 v;
varying mediump vec4 w;
uniform mat3 m3;
uniform mat3 n3;
uniform mat2 m2;
uniform float k;
uniform bool q;
uniform sampler2D s;
void main() {
    vec4 o = v;
    if ((m3 * v.xyz).x > (n3 * w.xyz).y) o = w;
    gl_FragColor = o;
}
