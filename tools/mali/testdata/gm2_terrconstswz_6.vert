attribute vec4 a_pos;
attribute vec3 a_v;
uniform mat4 u_m;
varying vec3 w;
void main()
{
    w = (u_m * sqrt(vec4(1.0, 4.0, 9.0, 16.0)).wzxy).xyz * a_v;
    gl_Position = a_pos;
}
