attribute vec4 a_position;
attribute vec4 a_c;
varying vec4 v_c;
void main()
{
    v_c = a_c;
    gl_Position = a_position;
}
