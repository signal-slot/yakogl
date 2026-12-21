attribute highp vec4 a_position;
varying mediump float v;
void main()
{
    gl_Position = a_position;
    v = a_position.x;
}
