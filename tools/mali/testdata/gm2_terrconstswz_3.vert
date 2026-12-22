attribute vec4 a_pos;
attribute vec3 a_v;
uniform mat3 u_m;
varying vec3 w;
void main()
{
    w = u_m * exp2(vec3(1.0, 2.0, 3.0)).zyx + a_v;
    gl_Position = a_pos;
}
