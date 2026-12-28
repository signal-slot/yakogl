attribute highp vec4 a_position;
attribute highp vec4 a_color;
varying mediump vec4 v_color;
void main (void)
{
    gl_Position = a_position;
    v_color = a_color;
}
