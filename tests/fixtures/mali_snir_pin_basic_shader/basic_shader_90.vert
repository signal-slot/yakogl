attribute vec4 dEQP_Position;
bool d = (bool(1));

void main()
{
	gl_Position = dEQP_Position;
	d = bool(int(d));
}
