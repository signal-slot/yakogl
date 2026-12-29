attribute highp vec4 a_position;
varying highp vec4 v_c;
void main()
{
    v_c = a_position * 0.5;
    gl_Position = a_position;
}
