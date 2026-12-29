attribute highp vec4 dEQP_Position;

struct Struct {mediump float a; mediump float b;};
uniform Struct val;
void main()
{
    gl_Position = dEQP_Position;

}
