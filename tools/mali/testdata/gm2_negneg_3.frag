#version 100
/* A lane product of two negated lanes of different varyings beside a
 * product with one negation: the first is `fmul(b, a)`, the second
 * `fneg(fmul(a, b))`. */
precision mediump float;
varying vec4 vertex_position;
varying vec3 vertex_normal;
void main(void)
{
    float a = (-vertex_position.x) * (-vertex_normal.x);
    float b = (-vertex_position.y) * vertex_normal.y;
    gl_FragColor = vec4(a, b, vertex_normal.z, 1.0);
}
