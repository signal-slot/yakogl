attribute highp vec4 dEQP_Position;

struct Struct {mediump ivec2 a; mediump ivec2 b;};
uniform Struct val;
varying mediump float res;
void main()
{
    res = vec2(val.a).x;
    gl_Position = dEQP_Position;

}
