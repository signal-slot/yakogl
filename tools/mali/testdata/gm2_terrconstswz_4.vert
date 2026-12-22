attribute vec4 a_pos;
attribute vec3 a_v;
uniform mat3 u_m;
varying vec3 w;
void main()
{
    w = exp2(vec3(1.0, 2.0, 3.0)).zyx * u_m;
    gl_Position = a_pos;
}
