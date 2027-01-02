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
    vec3 t = v.xyz * m3;
    vec3 x = t;
    gl_FragColor = vec4(x, 1.0);
}
